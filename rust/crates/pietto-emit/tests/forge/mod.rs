//! Forge builders of the emit group (L5-FORGE-INDEX §3; lane l5fx-emit). A forged-input port
//! rebuilds the project its Python test built through `_pietto_sql_emission.build_case`, from the
//! very modules and contract that call wrote (recorded per test node and call by
//! `stage2/prep/l5fx-emit/forge_record.py` on the c32efdd tests over the pure 0.2.3 package into
//! `tests/fixtures/<lane>.jsonl`), runs the same stages through this workspace's crates, then
//! forges the emission the way the test does and asserts the same refusal.
//!
//! Python mutates the frozen emission graph in place (`object.__setattr__`) or copies one node
//! (`dataclasses.replace`); the graph here is immutable `Arc`s, so a forgery builds the changed
//! node and every ancestor up to the query (`Unit`/`Scan` rebuilders below), sharing everything
//! else, which is what the verifiers read.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission::{
    EmissionArtifactBase, EmissionOutcome, emit_project_sql,
};
use pietto_emit::_project::project_sql_emission_ast::{SQLJoinQuery, SQLRowQuery, Unit};
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_project_sql_plan,
};
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

pub mod recorded_orders;

/// `_pietto_sql_emission.CONFIG`.
const CONFIG: &str = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";

/// One recorded `build_case` call.
#[derive(Debug, Clone)]
pub struct Record {
    /// The pytest node id (`tests/<file>.py::<function>[<params>]`).
    pub test: String,
    /// The call's index inside the test.
    pub call: usize,
    /// The project modules, sorted by name.
    pub files: BTreeMap<String, String>,
    pub contract: String,
    pub policy: String,
}

pub fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

pub fn text(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// Every record of `tests/fixtures/<fixture>.jsonl`, in file order, with 0.2.3's place of None
/// spelled in its orders.
pub fn records(fixture: &str) -> Vec<Record> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{fixture}.jsonl"));
    let data = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    data.lines()
        .map(|line| {
            let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
            let Value::Object(files) = field(&record, "files") else {
                panic!("files")
            };
            let Value::Int(call) = field(&record, "call") else {
                panic!("call")
            };
            assert!(
                matches!(field(&record, "target"), Value::Null),
                "a recorded target_request is not rebuilt here"
            );
            let contract = text(field(&record, "contract"));
            let mysql = (contract.replace(' ', "")).contains(r#""family":"mysql""#);
            Record {
                test: text(field(&record, "test")),
                call: call.decimal_unlimited().parse().expect("call"),
                files: files
                    .iter()
                    .map(|(name, body)| {
                        let Key::Str(name) = name else { panic!("name") };
                        let name = name.as_str().expect("UTF-8").to_owned();
                        (name, recorded_orders::source(&text(body), mysql))
                    })
                    .collect(),
                contract,
                policy: text(field(&record, "policy")),
            }
        })
        .collect()
}

/// The recorded calls of one Python test function, grouped by node id (one group per
/// parametrized case, in recording order): the case list a port runs over.
pub fn cases(fixture: &str, file: &str, function: &str) -> Vec<(String, Vec<Record>)> {
    let node = format!("tests/{file}.py::{function}");
    let mut groups: Vec<(String, Vec<Record>)> = Vec::new();
    for record in records(fixture) {
        let Some(rest) = record.test.strip_prefix(&node) else {
            continue;
        };
        if !(rest.is_empty() || rest.starts_with('[')) {
            continue;
        }
        let id = rest.to_owned();
        match groups.iter_mut().find(|(seen, _)| *seen == id) {
            Some((_, calls)) => calls.push(record),
            None => groups.push((id, vec![record])),
        }
    }
    assert!(!groups.is_empty(), "no recorded call of {node}");
    groups
}

/// A built case: the arena, the checked plan and the emission outcome.
pub struct Case {
    pub ast: Arc<Ast>,
    pub checked: Arc<ProjectSQLPlanVerification>,
    pub outcome: Arc<EmissionOutcome>,
}

/// `_pietto_sql_emission.build_case` over this workspace's crates, in a directory unique per
/// call (tests run in parallel and share case names).
pub fn build_case(record: &Record) -> Case {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let root = tmp.join(format!("forge_emit_{}_{call}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(root.join("pietto.toml"), CONFIG).expect("config");
    for (name, body) in &record.files {
        assert!(
            !name.contains('/') && name.ends_with(".pietto"),
            "closed fixture module path required"
        );
        std::fs::write(root.join(name), body).expect("module");
    }
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(
        &mut ast,
        &StrOrPath::Path(root.clone()),
        None,
        &BTreeSet::new(),
    );
    assert!(
        parsed.ok(),
        "probe source failed parsing: {:?}",
        parsed.diagnostics
    );
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("probe completion has no concrete root")
    };
    let ast = Arc::new(ast);
    let ir = build_project_query_block_ir(&completed, &ast).expect("ir");
    let bundle = build_project_query_block_ir_analysis_bundle(
        &verify_project_query_block_ir(&ir, &ast).expect("verified ir"),
    )
    .expect("bundle");
    let owners: Vec<_> = (ir.owners.iter())
        .filter(|owner| owner.identity.declared_name == "result")
        .collect();
    assert_eq!(owners.len(), 1, "probe selection is not unique");
    let selected = owners[0];
    let policy = match record.policy.as_str() {
        "preserve_literals" => ProjectSQLLiteralPolicy::PreserveLiterals,
        "bind_safe_literals" => ProjectSQLLiteralPolicy::BindSafeLiterals,
        other => panic!("policy {other}"),
    };
    let plan = build_project_sql_plan(&ast, &completed, &bundle, selected, policy).expect("plan");
    let checked = verify_project_sql_plan(&ast, &plan, &completed, &bundle, selected, policy, None)
        .expect("plan verification");
    let outcome = emit_project_sql(&ast, &checked, record.contract.as_bytes(), None, None);
    let _ = std::fs::remove_dir_all(&root);
    Case {
        ast,
        checked,
        outcome,
    }
}

impl Case {
    /// The exact artifact of a VERIFIED outcome.
    pub fn artifact(&self) -> &EmissionArtifactBase {
        assert_eq!(
            self.outcome.status, "VERIFIED",
            "{:?}",
            self.outcome.blockers
        );
        (self.outcome.artifact.as_ref())
            .and_then(|artifact| artifact.base())
            .expect("an exact artifact")
    }

    /// `artifact.ast`.
    pub fn query(&self) -> &Query {
        &self.artifact().ast
    }

    /// `query.units` of a JOIN query, else `query.bodies`.
    pub fn units(&self) -> Vec<Unit> {
        units(self.query())
    }
}

/// `query.units` (`SQLJoinQuery`) or `query.bodies` (`SQLRowQuery`).
pub fn units(query: &Query) -> Vec<Unit> {
    match query {
        Query::SQLRowQuery(q) => q.bodies.clone(),
        Query::SQLJoinQuery(q) => q.units.clone(),
        _ => panic!("not a row or JOIN query"),
    }
}

/// `replace(query, units=...)` / `replace(query, bodies=...)`: the same query over other units.
pub fn with_units(query: &Query, units: Vec<Unit>) -> Query {
    match query {
        Query::SQLRowQuery(q) => Query::SQLRowQuery(Arc::new(SQLRowQuery {
            request: q.request.clone(),
            bodies: units,
            nodes: q.nodes,
            written: Default::default(),
        })),
        Query::SQLJoinQuery(q) => Query::SQLJoinQuery(Arc::new(SQLJoinQuery {
            request: q.request.clone(),
            units,
            nodes: q.nodes,
            written: Default::default(),
        })),
        _ => panic!("not a row or JOIN query"),
    }
}

/// The query with `old` replaced by `new` wherever it is a unit (Python's
/// `tuple(new if u is old else u for u in query.units)`).
pub fn swap_unit(query: &Query, old: &Unit, new: Unit) -> Query {
    let units = units(query)
        .into_iter()
        .map(|unit| if unit == *old { new.clone() } else { unit })
        .collect();
    with_units(query, units)
}

/// `type(err) is kind and re.search(pattern, str(err))` for a refused call's error message.
#[macro_export]
macro_rules! assert_refused {
    ($result:expr, $message:expr) => {{
        match $result {
            Ok(value) => panic!("expected a refusal {:?}, got {:?}", $message, value),
            Err(error) => {
                let text = error.to_string();
                assert!(
                    text.contains($message),
                    "refusal {text:?} does not contain {:?}",
                    $message
                );
            }
        }
    }};
}

// ---- Block reads (`_pietto_sql_emission.block_reads` and `object.__setattr__` on a read). ----

use std::collections::HashMap;

use pietto_emit::_project::project_sql_emission_ast::{
    Producer, RowBody, RowColumn, RowJoinUse, RowNamedUse, RowPredicate, RowStageUse,
    RowValueColumn, Scan, Subject,
};
use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinColumn, JoinInput};
use pietto_emit::_project::project_sql_emission_results::{
    LimitValue, ResultLimit, ResultOrder, ResultOrderItem, RowResultBody, RowResultUse,
};
use pietto_emit::_project::project_sql_emission_rows::{
    Realization, RowValue, SQLBlockRead, SQLBlockTarget, SQLCapturedReference, SQLListOperation,
    SQLOperation,
};
use pietto_project_core::py::BoolOrStr;

/// A rewrite of one node, given the original node and its current copy (rebuilt when something
/// under it was): the forged node, or None to keep the copy.
pub type Hook<'a, T> = Option<&'a dyn Fn(&Arc<T>, &Arc<T>) -> Option<Arc<T>>>;

/// A rewrite of one block read (the first ports' only hook).
pub type ReadForge<'a> =
    &'a dyn Fn(&Arc<SQLBlockRead>, &Arc<SQLBlockRead>) -> Option<Arc<SQLBlockRead>>;

/// The nodes one forgery changes in place (Python `object.__setattr__` on them), one hook per
/// node class; every holder of a forged node sees the forged node.
#[derive(Default)]
pub struct Forge<'a> {
    pub read: Hook<'a, SQLBlockRead>,
    pub target: Hook<'a, SQLBlockTarget>,
    pub captured: Hook<'a, SQLCapturedReference>,
    pub input: Hook<'a, JoinInput>,
    pub join: Hook<'a, JoinBody>,
    pub result: Hook<'a, RowResultBody>,
}

fn hooked<T>(hook: Hook<'_, T>, old: &Arc<T>, current: Arc<T>) -> Arc<T> {
    hook.and_then(|forge| forge(old, &current))
        .unwrap_or(current)
}

/// The values a row value holds directly (operands, a read's operands and predicate).
fn children(value: &RowValue) -> Vec<RowValue> {
    match value {
        RowValue::SQLOperation(op) => op.operands.clone(),
        RowValue::SQLListOperation(op) => op.operands.clone(),
        RowValue::SQLBlockRead(read) => {
            let mut found = read.operands.clone();
            found.extend(read.predicate.clone());
            found
        }
        _ => Vec::new(),
    }
}

/// Every row value of a stage body: its value columns, then its predicate.
fn body_values(body: &RowBody) -> Vec<RowValue> {
    let mut found: Vec<RowValue> = (body.columns.iter())
        .filter_map(|column| match column {
            RowColumn::Value(column) => Some(column.value.clone()),
            _ => None,
        })
        .collect();
    found.extend(body.predicate.iter().map(|p| p.value.clone()));
    found
}

/// The stage bodies of a query's units (a result body's scanned body too).
fn row_bodies(query: &Query) -> Vec<Arc<RowBody>> {
    let mut found = Vec::new();
    for unit in units(query) {
        match unit {
            Unit::Row(body) => found.push(body),
            Unit::Result(result) => found.push(result.scan.body.clone()),
            _ => {}
        }
    }
    found
}

/// Every block read of the query's stage bodies, outermost first (Python's `block_reads`
/// walks every emission dataclass; the reads the ports forge sit in these bodies).
pub fn block_reads(query: &Query) -> Vec<Arc<SQLBlockRead>> {
    let mut found: Vec<Arc<SQLBlockRead>> = Vec::new();
    let mut pending: Vec<RowValue> = row_bodies(query)
        .iter()
        .flat_map(|b| body_values(b))
        .collect();
    pending.reverse();
    while let Some(value) = pending.pop() {
        if let RowValue::SQLBlockRead(read) = &value
            && !found.iter().any(|seen| Arc::ptr_eq(seen, read))
        {
            found.push(read.clone());
        }
        let mut inner = children(&value);
        inner.reverse();
        pending.extend(inner);
    }
    found
}

/// Every captured reference the rewrite reaches, inline let bodies included (Python's
/// `_nodes(query, SQLCapturedReference)`), in no order.
pub fn captured_refs(query: &Query) -> Vec<Arc<SQLCapturedReference>> {
    let found = std::cell::RefCell::new(Vec::new());
    let collect = |old: &Arc<SQLCapturedReference>, _: &Arc<SQLCapturedReference>| {
        found.borrow_mut().push(old.clone());
        None
    };
    let mut walk = Rewrite::with(Forge {
        captured: Some(&collect),
        ..Forge::default()
    });
    for unit in units(query) {
        walk.unit(&unit);
    }
    drop(walk);
    found.into_inner()
}

/// Every block read the rewrite reaches, inline let bodies and producers included (Python's
/// `_nodes(query, SQLBlockRead)`), in no order.
pub fn all_reads(query: &Query) -> Vec<Arc<SQLBlockRead>> {
    let found = std::cell::RefCell::new(Vec::new());
    let collect = |old: &Arc<SQLBlockRead>, _: &Arc<SQLBlockRead>| {
        found.borrow_mut().push(old.clone());
        None
    };
    let mut walk = Rewrite::new(&collect);
    for unit in units(query) {
        walk.unit(&unit);
    }
    drop(walk);
    found.into_inner()
}

/// The unit a producer is (panics on a source or Unnest producer).
pub fn producer_unit(producer: &Producer) -> &Unit {
    match producer {
        Producer::Unit(unit) => unit,
        _ => panic!("not a unit producer"),
    }
}

/// `unit.scan.body` as a producer (Python assigns the scanned body object itself).
pub fn scan_body(unit: &Unit) -> Producer {
    let scan = match unit {
        Unit::Row(body) => &body.scan,
        Unit::Result(result) => return Producer::Unit(Unit::Row(result.scan.body.clone())),
        _ => panic!("a unit without a scan"),
    };
    Producer::Unit(match scan {
        Scan::Stage(s) => Unit::Row(s.body.clone()),
        Scan::Named(s) => s.body.clone(),
        Scan::Result(s) => Unit::Row(s.body.clone()),
        Scan::Join(s) => Unit::Join(s.body.clone()),
        Scan::Source(_) | Scan::Input(_) => panic!("a source scan has no body"),
    })
}

/// The artifact over another query, its rendering's `ast` too (Python forges the one tree
/// both hold).
pub fn artifact_over(base: &EmissionArtifactBase, query: &Query) -> EmissionArtifactBase {
    let rendered = Arc::new(RenderedSQL {
        ast: query.clone(),
        sql: base.rendered.sql.clone(),
        events: base.rendered.events.clone(),
        expression_ranges: base.rendered.expression_ranges.clone(),
    });
    artifact_with(base, Some(rendered), Some(query.clone()))
}

/// `verify_project_sql_emission(artifact, request).verified` of the artifact over `query`.
pub fn emission_verified(base: &EmissionArtifactBase, query: &Query) -> bool {
    emission_issues(&artifact_over(base, query)).is_empty()
}

/// A byte corruption the row byte verifier and the whole emission check refuse (Python:
/// `assert not verify_row_bytes(...)` and `assert not verify_project_sql_emission(...).verified`).
pub fn assert_bytes_unverified(case: &Case, corrupted: &str, id: &str) {
    let artifact = case.artifact();
    let sql = std::str::from_utf8(&artifact.rendered.sql).expect("UTF-8");
    assert_ne!(corrupted, sql, "{id}: the corruption changed nothing");
    let changed = Arc::new(rendered_with(
        &artifact.rendered,
        corrupted.as_bytes().to_vec(),
    ));
    assert_eq!(
        pietto_emit::_project::project_sql_emission_verification::verify_row_bytes(
            &case.ast,
            &artifact.ast,
            &changed
        ),
        Ok(false),
        "{id}"
    );
    let issues = emission_issues(&artifact_with(artifact, Some(changed), None));
    assert!(!issues.is_empty(), "{id}");
}

// ---- Copies (`dataclasses.replace`): a new identity with the same fields; set what a forge
// changes, then wrap it in an `Arc`. ----

pub fn copy_read(read: &SQLBlockRead) -> SQLBlockRead {
    SQLBlockRead {
        original: read.original.clone(),
        target: read.target.clone(),
        realization: read.realization.clone(),
        kind: read.kind.clone(),
        column: read.column,
        operands: read.operands.clone(),
        predicate: read.predicate.clone(),
    }
}

pub fn copy_target(target: &SQLBlockTarget) -> SQLBlockTarget {
    SQLBlockTarget {
        r#use: target.r#use.clone(),
        producer: target.producer.clone(),
        source: target.source.clone(),
        symbol: target.symbol.clone(),
    }
}

pub fn copy_captured(reference: &SQLCapturedReference) -> SQLCapturedReference {
    SQLCapturedReference {
        original: reference.original.clone(),
        capture: reference.capture.clone(),
        column: reference.column.clone(),
        realization: reference.realization.clone(),
        scope: reference.scope.clone(),
    }
}

pub fn copy_input(input: &JoinInput) -> JoinInput {
    JoinInput {
        original: input.original.clone(),
        ordinal: input.ordinal,
        r#use: input.r#use.clone(),
        producer: input.producer.clone(),
        symbol: input.symbol.clone(),
        columns: input.columns.clone(),
        ports: input.ports.clone(),
        source: input.source.clone(),
        lost_field: input.lost_field,
    }
}

pub fn copy_join(join: &JoinBody) -> JoinBody {
    JoinBody {
        narrowed: join.narrowed,
        join: join.join.clone(),
        index: join.index,
        inputs: join.inputs.clone(),
        equalities: join.equalities.clone(),
        predicate: join.predicate.clone(),
        latest: join.latest.clone(),
        columns: join.columns.clone(),
        symbol: join.symbol.clone(),
        cte_columns: join.cte_columns.clone(),
        membership: join.membership,
        sentinel: join.sentinel.clone(),
    }
}

pub fn copy_join_column(column: &JoinColumn) -> JoinColumn {
    JoinColumn {
        position: column.position,
        port: column.port.clone(),
        r#match: column.r#match.clone(),
        label: column.label.clone(),
        symbol: column.symbol.clone(),
        column: column.column.clone(),
        scope: column.scope.clone(),
        read: column.read.clone(),
    }
}

pub fn copy_result(result: &RowResultBody) -> RowResultBody {
    RowResultBody {
        definition: result.definition.clone(),
        boundaries: result.boundaries.clone(),
        index: result.index,
        scan: result.scan.clone(),
        columns: result.columns.clone(),
        terminals: result.terminals.clone(),
        distinct: result.distinct.clone(),
        order: result.order.clone(),
        limit: result.limit.clone(),
        r#final: result.r#final,
        symbol: result.symbol.clone(),
        cte_columns: result.cte_columns.clone(),
        predicate: (),
        aggregation: (),
        window: (),
        ordinal: result.ordinal.clone(),
    }
}

/// `replace(result.limit, value=value)`.
pub fn limit_with(limit: &ResultLimit, value: i64) -> Arc<ResultLimit> {
    Arc::new(ResultLimit {
        limit: limit.limit.clone(),
        boundary: limit.boundary.clone(),
        value: LimitValue::Static(value),
    })
}

/// `result.order` with `items[0].direction = direction`.
pub fn order_with_first_direction(order: &ResultOrder, direction: &str) -> Arc<ResultOrder> {
    let mut items = order.items.clone();
    let first = &items[0];
    items[0] = Arc::new(ResultOrderItem {
        position: first.position,
        item: first.item.clone(),
        expression: first.expression.clone(),
        r#use: first.r#use.clone(),
        port: first.port.clone(),
        read: first.read.clone(),
        direction: direction.to_owned(),
        nulls: first.nulls,
        carrier: first.carrier.clone(),
    });
    Arc::new(ResultOrder {
        order: order.order.clone(),
        boundary: order.boundary.clone(),
        carrier: order.carrier.clone(),
        items,
    })
}

pub fn copy_body(body: &RowBody) -> RowBody {
    RowBody {
        definition: body.definition.clone(),
        block: body.block.clone(),
        index: body.index,
        scan: body.scan.clone(),
        columns: body.columns.clone(),
        terminals: body.terminals.clone(),
        predicate: body.predicate.clone(),
        r#final: body.r#final,
        symbol: body.symbol.clone(),
        cte_columns: body.cte_columns.clone(),
        aggregation: body.aggregation.clone(),
        window: body.window.clone(),
        laterals: body.laterals.clone(),
        apart: body.apart,
    }
}

pub fn value_column_with(column: &RowValueColumn, value: RowValue) -> Arc<RowValueColumn> {
    Arc::new(RowValueColumn {
        ordinal: column.ordinal,
        export: column.export.clone(),
        projection: column.projection.clone(),
        site: column.site.clone(),
        expression: column.expression.clone(),
        value,
        symbol: column.symbol.clone(),
        label: column.label.clone(),
        column: column.column.clone(),
        link: column.link.clone(),
    })
}

/// `replace(realization, nullable=nullable)`.
pub fn realization_with(realization: &Realization, nullable: bool) -> Arc<Realization> {
    let mut copy = realization.clone();
    copy.nullable = BoolOrStr::Bool(nullable);
    Arc::new(copy)
}

/// `replace(query, bodies=(*bodies[:-1], replace(final, columns=columns)))` with
/// `columns[index] = replace(columns[index], value=value)`: a copy, not an in-place change.
pub fn with_final_value(query: &Query, index: usize, value: RowValue) -> Query {
    let mut bodies = units(query);
    let Some(Unit::Row(last)) = bodies.last() else {
        panic!("the final body is not a stage body")
    };
    let mut copy = copy_body(last);
    let RowColumn::Value(column) = &copy.columns[index] else {
        panic!("not a value column")
    };
    copy.columns[index] = RowColumn::Value(value_column_with(column, value));
    *bodies.last_mut().expect("final") = Unit::Row(Arc::new(copy));
    with_units(query, bodies)
}

/// `replace(read, ...)` with the fields a forge changes.
pub fn read_with(
    read: &SQLBlockRead,
    target: Option<Arc<SQLBlockTarget>>,
    kind: Option<&str>,
    operands: Option<Vec<RowValue>>,
    predicate: Option<Option<RowValue>>,
) -> Arc<SQLBlockRead> {
    let mut copy = copy_read(read);
    if let Some(target) = target {
        copy.target = target;
    }
    if let Some(kind) = kind {
        copy.kind = kind.to_owned();
    }
    if let Some(operands) = operands {
        copy.operands = operands;
    }
    if let Some(predicate) = predicate {
        copy.predicate = predicate;
    }
    Arc::new(copy)
}

/// `replace(target, producer=...)`.
pub fn target_with_producer(target: &SQLBlockTarget, producer: Producer) -> Arc<SQLBlockTarget> {
    let mut copy = copy_target(target);
    copy.producer = producer;
    Arc::new(copy)
}

/// Python's in-place `object.__setattr__` on nodes of the frozen emission graph, as a rebuild:
/// every unit, stage body, JOIN body and value that reaches a forged node (through a stage,
/// named, result or JOIN scan, a JOIN input or a block read's producer) is rebuilt once,
/// memoized by identity, so the rebuilt graph keeps every `is` link the verifiers check;
/// everything else stays shared.
pub struct Rewrite<'a> {
    forge: Forge<'a>,
    bodies: HashMap<*const RowBody, Arc<RowBody>>,
    units: HashMap<*const (), Unit>,
    joins: HashMap<*const JoinBody, Arc<JoinBody>>,
    inputs: HashMap<*const JoinInput, Arc<JoinInput>>,
    reads: HashMap<*const SQLBlockRead, Arc<SQLBlockRead>>,
    targets: HashMap<*const SQLBlockTarget, Arc<SQLBlockTarget>>,
    captured: HashMap<*const SQLCapturedReference, Arc<SQLCapturedReference>>,
}

fn unit_key(unit: &Unit) -> *const () {
    match unit {
        Unit::Row(u) => Arc::as_ptr(u).cast(),
        Unit::Result(u) => Arc::as_ptr(u).cast(),
        Unit::Join(u) => Arc::as_ptr(u).cast(),
        Unit::Set(u) => Arc::as_ptr(u).cast(),
        Unit::Values(u) => Arc::as_ptr(u).cast(),
    }
}

impl<'a> Rewrite<'a> {
    pub fn new(read: ReadForge<'a>) -> Self {
        Self::with(Forge {
            read: Some(read),
            ..Forge::default()
        })
    }

    pub fn with(forge: Forge<'a>) -> Self {
        Self {
            forge,
            bodies: HashMap::new(),
            units: HashMap::new(),
            joins: HashMap::new(),
            inputs: HashMap::new(),
            reads: HashMap::new(),
            targets: HashMap::new(),
            captured: HashMap::new(),
        }
    }

    /// The query over its rewritten units (panics when the forge reached no node).
    pub fn query(&mut self, query: &Query) -> Query {
        let old = units(query);
        let new: Vec<Unit> = old.iter().map(|unit| self.unit(unit)).collect();
        assert!(
            old.iter()
                .zip(&new)
                .any(|(a, b)| unit_key(a) != unit_key(b)),
            "the forge reached no node"
        );
        let written = match query {
            Query::SQLRowQuery(q) => q.written.get().cloned(),
            Query::SQLJoinQuery(q) => q.written.get().cloned(),
            _ => None,
        };
        let forged = with_units(query, new);
        // The statement's own copies of the units, whose nodes the requirements name, too.
        if let Some(written) = written {
            let written = written.iter().map(|unit| self.unit(unit)).collect();
            let set = match &forged {
                Query::SQLRowQuery(q) => q.written.set(written),
                Query::SQLJoinQuery(q) => q.written.set(written),
                _ => Ok(()),
            };
            assert!(set.is_ok(), "a new query");
        }
        forged
    }

    pub fn unit(&mut self, unit: &Unit) -> Unit {
        if let Some(done) = self.units.get(&unit_key(unit)) {
            return done.clone();
        }
        let new = match unit {
            Unit::Row(body) => Unit::Row(self.body(body)),
            Unit::Result(result) => Unit::Result(self.result(result)),
            Unit::Join(join) => Unit::Join(self.join(join)),
            // shortcut: SET and VALUES units are kept (no port forges inside them yet); extend
            // when a port's forged node sits under one.
            Unit::Set(_) | Unit::Values(_) => unit.clone(),
        };
        self.units.insert(unit_key(unit), new.clone());
        new
    }

    fn producer(&mut self, producer: &Producer) -> Producer {
        match producer {
            Producer::Unit(unit) => Producer::Unit(self.unit(unit)),
            other => other.clone(),
        }
    }

    fn result(&mut self, result: &Arc<RowResultBody>) -> Arc<RowResultBody> {
        let body = self.body(&result.scan.body);
        let current = if Arc::ptr_eq(&body, &result.scan.body) {
            result.clone()
        } else {
            let mut copy = copy_result(result);
            copy.scan = Arc::new(RowResultUse {
                body,
                boundary: result.scan.boundary.clone(),
                symbol: result.scan.symbol.clone(),
            });
            Arc::new(copy)
        };
        hooked(self.forge.result, result, current)
    }

    fn input(&mut self, input: &Arc<JoinInput>) -> Arc<JoinInput> {
        if let Some(done) = self.inputs.get(&Arc::as_ptr(input)) {
            return done.clone();
        }
        let producer = self.producer(&input.producer);
        let current = if producer == input.producer {
            input.clone()
        } else {
            let mut copy = copy_input(input);
            copy.producer = producer;
            Arc::new(copy)
        };
        let new = hooked(self.forge.input, input, current);
        self.inputs.insert(Arc::as_ptr(input), new.clone());
        new
    }

    fn join(&mut self, join: &Arc<JoinBody>) -> Arc<JoinBody> {
        if let Some(done) = self.joins.get(&Arc::as_ptr(join)) {
            return done.clone();
        }
        let inputs = (self.input(&join.inputs.0), self.input(&join.inputs.1));
        let predicate = join.predicate.as_ref().map(|value| self.value(value));
        let same_predicate = match (&predicate, &join.predicate) {
            (Some(a), Some(b)) => same_value(a, b),
            _ => true,
        };
        let current = if Arc::ptr_eq(&inputs.0, &join.inputs.0)
            && Arc::ptr_eq(&inputs.1, &join.inputs.1)
            && same_predicate
        {
            join.clone()
        } else {
            let mut copy = copy_join(join);
            copy.inputs = inputs;
            copy.predicate = predicate;
            Arc::new(copy)
        };
        let new = hooked(self.forge.join, join, current);
        self.joins.insert(Arc::as_ptr(join), new.clone());
        new
    }

    fn scan(&mut self, scan: &Scan) -> Scan {
        match scan {
            Scan::Stage(s) => {
                let body = self.body(&s.body);
                if Arc::ptr_eq(&body, &s.body) {
                    return scan.clone();
                }
                Scan::Stage(Arc::new(RowStageUse {
                    body,
                    block: s.block.clone(),
                    symbol: s.symbol.clone(),
                }))
            }
            Scan::Named(s) => {
                let body = self.unit(&s.body);
                if body == s.body {
                    return scan.clone();
                }
                Scan::Named(Arc::new(RowNamedUse {
                    body,
                    r#use: s.r#use.clone(),
                    symbol: s.symbol.clone(),
                    binding: s.binding.clone(),
                }))
            }
            Scan::Result(s) => {
                let body = self.body(&s.body);
                if Arc::ptr_eq(&body, &s.body) {
                    return scan.clone();
                }
                Scan::Result(Arc::new(RowResultUse {
                    body,
                    boundary: s.boundary.clone(),
                    symbol: s.symbol.clone(),
                }))
            }
            Scan::Join(s) => {
                let body = self.join(&s.body);
                if Arc::ptr_eq(&body, &s.body) {
                    return scan.clone();
                }
                Scan::Join(Arc::new(RowJoinUse {
                    body,
                    tail: s.tail.clone(),
                    symbol: s.symbol.clone(),
                }))
            }
            Scan::Source(_) | Scan::Input(_) => scan.clone(),
        }
    }

    pub fn body(&mut self, body: &Arc<RowBody>) -> Arc<RowBody> {
        if let Some(done) = self.bodies.get(&Arc::as_ptr(body)) {
            return done.clone();
        }
        let scan = self.scan(&body.scan);
        let mut changed = scan != body.scan;
        let columns: Vec<RowColumn> = (body.columns.iter())
            .map(|column| match column {
                RowColumn::Value(c) => {
                    let value = self.value(&c.value);
                    if same_value(&value, &c.value) {
                        return column.clone();
                    }
                    changed = true;
                    RowColumn::Value(value_column_with(c, value))
                }
                _ => column.clone(),
            })
            .collect();
        let predicate = body.predicate.as_ref().map(|p| {
            let value = self.value(&p.value);
            if same_value(&value, &p.value) {
                return p.clone();
            }
            changed = true;
            Arc::new(RowPredicate {
                original: p.original.clone(),
                expression: p.expression.clone(),
                value,
                guard_copy: p.guard_copy,
            })
        });
        let new = if changed {
            let mut copy = copy_body(body);
            copy.scan = scan;
            copy.columns = columns;
            copy.predicate = predicate;
            Arc::new(copy)
        } else {
            body.clone()
        };
        self.bodies.insert(Arc::as_ptr(body), new.clone());
        new
    }

    fn values(&mut self, values: &[RowValue]) -> Option<Vec<RowValue>> {
        let new: Vec<RowValue> = values.iter().map(|v| self.value(v)).collect();
        (!new.iter().zip(values).all(|(a, b)| same_value(a, b))).then_some(new)
    }

    /// The value with every hooked node rewritten (the same value when nothing under it
    /// changed).
    pub fn value(&mut self, value: &RowValue) -> RowValue {
        match value {
            RowValue::SQLOperation(op) => match self.values(&op.operands) {
                Some(operands) => RowValue::SQLOperation(Arc::new(SQLOperation {
                    original: op.original.clone(),
                    kind: op.kind.clone(),
                    operands,
                    repeats: op.repeats.clone(),
                    realization: op.realization.clone(),
                })),
                None => value.clone(),
            },
            RowValue::SQLListOperation(op) => match self.values(&op.operands) {
                Some(operands) => RowValue::SQLListOperation(Arc::new(SQLListOperation {
                    original: op.original.clone(),
                    operation: op.operation.clone(),
                    port: op.port.clone(),
                    read: op.read.clone(),
                    symbol: op.symbol.clone(),
                    operands,
                    realization: op.realization.clone(),
                })),
                None => value.clone(),
            },
            RowValue::SQLBlockRead(read) => RowValue::SQLBlockRead(self.read(read)),
            RowValue::SQLCapturedReference(reference) => {
                if let Some(done) = self.captured.get(&Arc::as_ptr(reference)) {
                    return RowValue::SQLCapturedReference(done.clone());
                }
                let new = hooked(self.forge.captured, reference, reference.clone());
                self.captured.insert(Arc::as_ptr(reference), new.clone());
                RowValue::SQLCapturedReference(new)
            }
            _ => value.clone(),
        }
    }

    fn read(&mut self, read: &Arc<SQLBlockRead>) -> Arc<SQLBlockRead> {
        if let Some(done) = self.reads.get(&Arc::as_ptr(read)) {
            return done.clone();
        }
        let operands = self.values(&read.operands);
        let predicate = read.predicate.as_ref().map(|p| self.value(p));
        let predicate_changed = match (&predicate, &read.predicate) {
            (Some(a), Some(b)) => !same_value(a, b),
            _ => false,
        };
        let target = self.target(&read.target);
        let target = (!Arc::ptr_eq(&target, &read.target)).then_some(target);
        let current = if operands.is_some() || predicate_changed || target.is_some() {
            read_with(
                read,
                target,
                None,
                operands,
                predicate_changed.then_some(predicate),
            )
        } else {
            read.clone()
        };
        let new = hooked(self.forge.read, read, current);
        self.reads.insert(Arc::as_ptr(read), new.clone());
        new
    }

    fn target(&mut self, target: &Arc<SQLBlockTarget>) -> Arc<SQLBlockTarget> {
        if let Some(done) = self.targets.get(&Arc::as_ptr(target)) {
            return done.clone();
        }
        let producer = self.producer(&target.producer);
        let current = if producer == target.producer {
            target.clone()
        } else {
            target_with_producer(target, producer)
        };
        let new = hooked(self.forge.target, target, current);
        self.targets.insert(Arc::as_ptr(target), new.clone());
        new
    }

    /// A requirement's subject as the rebuilt graph holds it: a rebuilt unit, block target
    /// or JOIN input is the same Python object, forged in place.
    fn subject(&self, subject: &Subject, old: &Query, new: &Query) -> Subject {
        match subject {
            Subject::Unit(Unit::Row(body)) => (self.bodies.get(&Arc::as_ptr(body)))
                .map(|body| Subject::Unit(Unit::Row(body.clone()))),
            Subject::Unit(Unit::Join(join)) => (self.joins.get(&Arc::as_ptr(join)))
                .map(|join| Subject::Unit(Unit::Join(join.clone()))),
            Subject::Unit(unit) => {
                (self.units.get(&unit_key(unit))).map(|u| Subject::Unit(u.clone()))
            }
            Subject::Target(target) => (self.targets.get(&Arc::as_ptr(target)))
                .map(|target| Subject::Target(target.clone())),
            Subject::Input(input) => {
                (self.inputs.get(&Arc::as_ptr(input))).map(|input| Subject::Input(input.clone()))
            }
            Subject::Query(query) if query == old => Some(Subject::Query(new.clone())),
            _ => None,
        }
        .unwrap_or_else(|| subject.clone())
    }
}

/// The artifact with its tree forged in place (Python `object.__setattr__` on nodes of
/// `artifact.ast`): the rendering's `ast` and the generated requirements' subjects hold the
/// rebuilt nodes, as they hold the one mutated object in Python.
pub fn forge_artifact(base: &EmissionArtifactBase, forge: Forge) -> EmissionArtifactBase {
    let mut rewrite = Rewrite::with(forge);
    let query = rewrite.query(&base.ast);
    let mut artifact = artifact_over(base, &query);
    artifact.generated_requirements = (base.generated_requirements.iter())
        .map(|item| GeneratedRequirement {
            kind: item.kind.clone(),
            subject: rewrite.subject(&item.subject, &base.ast, &query),
            rule: item.rule.clone(),
            premises: item.premises.clone(),
            evidence: item.evidence.clone(),
        })
        .collect();
    artifact
}

/// Python `is` of two row values.
fn same_value(a: &RowValue, b: &RowValue) -> bool {
    match (a, b) {
        (RowValue::SQLOperation(a), RowValue::SQLOperation(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLListOperation(a), RowValue::SQLListOperation(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLBlockRead(a), RowValue::SQLBlockRead(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLCapturedReference(a), RowValue::SQLCapturedReference(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLStageReference(a), RowValue::SQLStageReference(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLParameterRead(a), RowValue::SQLParameterRead(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLNull(a), RowValue::SQLNull(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLAnchor(a), RowValue::SQLAnchor(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLUnary(a), RowValue::SQLUnary(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// The query with every read `forge` answers forged (Python: `object.__setattr__` on it).
pub fn map_query(query: &Query, forge: ReadForge) -> Query {
    Rewrite::new(forge).query(query)
}

/// The query with the unit `old` replaced by `new` (Python: the builder stubbed to return the
/// changed unit), every unit that reaches `old` rebuilt so its `is` links name `new`.
pub fn replace_unit(query: &Query, old: &Unit, new: Unit) -> Query {
    let mut rewrite = Rewrite::new(&|_, _| None);
    rewrite.units.insert(unit_key(old), new);
    rewrite.query(query)
}

/// The query with every node `forge` answers forged in place.
pub fn forge_query(query: &Query, forge: Forge) -> Query {
    Rewrite::with(forge).query(query)
}

/// Python's in-place forgery checked against a control: `forge(false)` must rebuild the hooked
/// nodes unchanged and still `pass` (so the refusal is the forged field's, not the rebuild's);
/// `forge(true)` forges them, and `pass` must refuse it.
pub fn assert_forge_refused<T>(
    built: &T,
    forge: &dyn Fn(bool) -> T,
    pass: &dyn Fn(&T) -> bool,
    id: &str,
) {
    assert!(pass(built), "{id}: the built tree does not pass");
    assert!(
        pass(&forge(false)),
        "{id}: the unchanged rebuild is refused"
    );
    assert!(!pass(&forge(true)), "{id}: the forgery passes");
}

// ---- Rendered bytes and artifacts (`dataclasses.replace` of `rendered` and the artifact). ----

use pietto_emit::_project::project_sql_emission_ast::{GeneratedRequirement, OriginalRequirement};
use pietto_emit::_project::project_sql_emission_rendering::RenderedSQL;

/// `replace(rendered, sql=...)`.
pub fn rendered_with(rendered: &RenderedSQL, sql: Vec<u8>) -> RenderedSQL {
    RenderedSQL {
        ast: rendered.ast.clone(),
        sql,
        events: rendered.events.clone(),
        expression_ranges: rendered.expression_ranges.clone(),
    }
}

/// `replace(artifact, rendered=..., ast=...)`: the requirement lists are held by value here, so
/// the copy holds equal items (no verifier reads their identity: `verify_requirements` compares
/// fields).
pub fn artifact_with(
    base: &EmissionArtifactBase,
    rendered: Option<Arc<RenderedSQL>>,
    ast: Option<Query>,
) -> EmissionArtifactBase {
    EmissionArtifactBase {
        arena: base.arena.clone(),
        request: base.request.clone(),
        ast: ast.unwrap_or_else(|| base.ast.clone()),
        rendered: rendered.unwrap_or_else(|| base.rendered.clone()),
        original_requirements: (base.original_requirements.iter())
            .map(|item| OriginalRequirement {
                entry: item.entry.clone(),
                rule: item.rule.clone(),
            })
            .collect(),
        generated_requirements: (base.generated_requirements.iter())
            .map(|item| GeneratedRequirement {
                kind: item.kind.clone(),
                subject: item.subject.clone(),
                rule: item.rule.clone(),
                premises: item.premises.clone(),
                evidence: item.evidence.clone(),
            })
            .collect(),
        fixed_values: base.fixed_values.clone(),
        parameter_uses: base.parameter_uses.clone(),
        proven: Default::default(),
    }
}

/// `verify_project_sql_emission(artifact, artifact.request).issues` of an artifact copy.
pub fn emission_issues(base: &EmissionArtifactBase) -> Vec<&'static str> {
    pietto_emit::_project::project_sql_emission_verification::_verify_base_structure(
        Some(base),
        &base.request,
        None,
    )
}

/// The case parameter of a pytest node id among `choices` (`[a-b]` ids join each
/// parametrize's value with `-`).
pub fn param<'a>(id: &str, choices: &[&'a str]) -> &'a str {
    let inner = id.trim_start_matches('[').trim_end_matches(']');
    let found: Vec<&str> = (choices.iter().copied())
        .filter(|choice| inner.split('-').any(|part| part == *choice))
        .collect();
    assert_eq!(found.len(), 1, "{id}: {choices:?}");
    found[0]
}

/// A byte corruption of a VERIFIED artifact (Python: `replace(rendered, sql=corrupted)`): the
/// row byte verifier refuses it, and the whole emission check names `sql_bytes_or_ranges`.
pub fn assert_bytes_refused(case: &Case, corrupted: &str, id: &str) {
    let artifact = case.artifact();
    let sql = std::str::from_utf8(&artifact.rendered.sql).expect("UTF-8");
    assert_ne!(corrupted, sql, "{id}: the corruption changed nothing");
    let changed = Arc::new(rendered_with(
        &artifact.rendered,
        corrupted.as_bytes().to_vec(),
    ));
    assert_eq!(
        pietto_emit::_project::project_sql_emission_verification::verify_row_bytes(
            &case.ast,
            &artifact.ast,
            &changed
        ),
        Ok(false),
        "{id}"
    );
    let issues = emission_issues(&artifact_with(artifact, Some(changed), None));
    assert!(issues.contains(&"sql_bytes_or_ranges"), "{id}: {issues:?}");
}

// ---- `graft!` (the shape of pietto-plan's `tests/forge`): a copy of any listed emission
// record with some fields set, for the `dataclasses.replace` forgeries. ----

pub trait Graft {
    fn forge_copy(&self) -> Self;
}

macro_rules! graftable {
    ($($ty:path { $($field:ident),* $(,)? })*) => {$(
        impl Graft for $ty {
            fn forge_copy(&self) -> Self {
                Self { $($field: self.$field.clone()),* }
            }
        }
    )*};
}

/// `dataclasses.replace(value, field=changed, ...)` without a check (the emission records have
/// no `__post_init__`): a copy with the fields set.
#[macro_export]
macro_rules! graft {
    ($base:expr $(, $field:ident = $value:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut forged = {
            use $crate::forge::Graft as _;
            $base.forge_copy()
        };
        $(forged.$field = $value;)*
        forged
    }};
}

graftable! {
    pietto_emit::_project::project_sql_emission_ast::RowCarryColumn { ordinal, export, input_port, read, symbol, label, column }
    pietto_emit::_project::project_sql_emission_ast::RowValueColumn { ordinal, export, projection, site, expression, value, symbol, label, column, link }
    pietto_emit::_project::project_sql_emission_aggregation::AggregateProjectionColumn { ordinal, export, projection, input_port, read, symbol, label, column }
    pietto_emit::_project::project_sql_emission_ast::RowBody { definition, block, index, scan, columns, terminals, predicate, r#final, symbol, cte_columns, aggregation, window, laterals, apart }
    pietto_emit::_project::project_sql_emission_results::ResultDistinct { distinct, boundary, fields }
    pietto_emit::_project::project_sql_emission_results::ResultOrder { order, boundary, carrier, items }
    pietto_emit::_project::project_sql_emission_results::ResultOrderItem { position, item, expression, r#use, port, read, direction, nulls, carrier }
    pietto_emit::_project::project_sql_emission_results::ResultLimit { limit, boundary, value }
    pietto_emit::_project::project_sql_emission_results::RowResultUse { body, boundary, symbol }
    pietto_emit::_project::project_sql_emission_results::RowResultBody { definition, boundaries, index, scan, columns, terminals, distinct, order, limit, r#final, symbol, cte_columns, predicate, aggregation, window, ordinal }
    pietto_emit::_project::project_sql_emission_sets::SetBody { definition, body, index, kind, quantifier, operands, columns, terminals, r#final, symbol, cte_columns, predicate, aggregation, window }
    pietto_emit::_project::project_sql_emission_sets::SetOperandBody { position, operand, r#use, producer, source, symbol, columns, inputs }
    pietto_emit::_project::project_sql_emission_sets::SetColumn { ordinal, source, export, output, inputs, realization, symbol, label, column }
    pietto_emit::_project::project_sql_emission_ast::SQLColumn { ordinal, scan, source_field, source_port, input_port, export, projection, symbol, label, producer, origin }
    pietto_emit::_project::project_sql_emission_rendering::RenderedSQL { ast, sql, events, expression_ranges }
    pietto_emit::_project::project_sql_emission_rendering::RenderingEvent { kind, role, subject, start, end, origins }
    pietto_emit::_project::project_sql_emission_contract::BoundSource { owner, selector, namespace, name, fields, position, row_security }
    pietto_emit::_project::project_sql_emission_contract::PreparedEmission { arena, verification, accepted_bytes, normalized_bytes, family, release, sources, premises, target_request, report, source_map, assessment, layout, input_blockers, scalar_meaning, rewrite, early, proven }
    pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification { plan, completed, analysis_bundle, selected_owner, literal_policy, envelope, issues }
    pietto_emit::_project::project_sql_emission_ast::SQLLiteralColumn { ordinal, scan, export, projection, symbol, label, origin, value, producer }
    pietto_plan::_project::project_sql_emission_parameters::SQLAnchor { original, physical_type, operand, label }
    pietto_plan::_project::project_sql_emission_parameters::SQLParameter { original, site, fixed, r#use }
    pietto_plan::_project::project_sql_emission_parameters::LiteralOrigin { value, export, terminal }
    pietto_plan::_project::project_sql_plan_literals::ProjectSQLFixedLiteralValue { r#ref, slot, tag, value }
    pietto_emit::_project::project_sql_emission_rows::StageColumn { position, name, terminal, realization, field, source_port, literal, scope, aggregate, window, mean }
    pietto_emit::_project::project_sql_emission_rows::Realization { tag, storage, nullable, domain, proven_int_range, binding, varies, absent, obligation, proven_most, origins }
    pietto_plan::_project::project_sql_plan::ProjectSQLPlan { literal_policy, parameters, literal_sites, literal_slots, bind_uses, fixed_envelope, scope, bindings, sources, blocks, input_uses, source_ports, input_ports, all_exports, exports, projections, boundaries, expression_block_uses, captures, symbols, origins, demands, expression_sites, expressions, operands, stage_ports, let_values, filters, joins, join_inputs, join_ports, relationship_matches, join_tails, single_matches, single_match_proofs, aggregations, group_keys, aggregates, aggregate_projections, aggregate_risks, windows, window_uses, window_arguments, window_policies, window_projections, result_boundaries, result_ports, distincts, quotient_fields, orders, order_items, order_expressions, order_uses, hidden_order_requirements, result_limits, result_exports, set_bodies, set_operands, set_inputs, set_columns, values_bodies, values_columns, collects, unnests }
    pietto_plan::_project::project_sql_plan_expressions::ProjectSQLParameterRead { r#ref, site, value_type, expression, parameter }
}

impl Graft for pietto_emit::_project::project_sql_emission_ast::SQLSelect {
    /// The copy writes its own columns.
    fn forge_copy(&self) -> Self {
        Self {
            request: self.request.clone(),
            scan: self.scan.clone(),
            columns: self.columns.clone(),
            definition: self.definition.clone(),
            ctes: self.ctes.clone(),
            written: Default::default(),
        }
    }
}

/// `_with_final(query, body)`: the query with its last unit replaced (a copy).
pub fn with_final(query: &Query, unit: Unit) -> Query {
    let mut all = units(query);
    *all.last_mut().expect("a final unit") = unit;
    with_units(query, all)
}

/// `json.loads(serialize_project_sql_emission(outcome))` of a case.
pub fn document(case: &Case) -> Value {
    let bytes =
        pietto_emit::_project::project_sql_emission::serialize_project_sql_emission(&case.outcome)
            .expect("serialized");
    let text = std::str::from_utf8(&bytes).expect("UTF-8");
    loads(&PyStr::from(text), &mut Hooks::default()).expect("document")
}

// ---- Shared facts of the construct ports (the `*_renders_its_let_inline` tests). ----

/// One expected value of the construct ports' tables, which `stage2/prep/l5fx-emit/expected_sql.py`
/// reads (never runs) from the Python test sources into `tests/fixtures/forge_l5fx_emit_expected.json`.
pub fn expected(stem: &str, table: &str, key: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fx_emit_expected.json");
    let data = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let all = loads(&PyStr::from(data.as_str()), &mut Hooks::default()).expect("expected tables");
    field(field(field(&all, stem), table), key).clone()
}

/// `checked.plan` (`type(plan) is ProjectSQLPlan`).
pub fn plan_of(case: &Case) -> Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlan> {
    match &case.checked.plan {
        pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) => {
            plan.clone()
        }
        _ => panic!("the plan is unavailable"),
    }
}

/// `[(r.kind, r.rule) for r in artifact.generated_requirements].count((kind, rule))`.
pub fn requirement_count(artifact: &EmissionArtifactBase, kind: &str, rule: &str) -> usize {
    (artifact.generated_requirements.iter())
        .filter(|r| r.kind == kind && r.rule == rule)
        .count()
}

/// `[(use.ordinal, use.server_index) for use in artifact.parameter_uses]`.
pub fn use_indexes(artifact: &EmissionArtifactBase) -> Vec<(i64, i64)> {
    (artifact.parameter_uses.iter())
        .map(|u| (u.ordinal, u.server_index))
        .collect()
}

/// `transport.build_project_sql_plan_portable(checked)` raises `TransportError` with
/// `RuntimeIssue.UNSUPPORTED_VALUE`: the plan transport has no capture record yet and refuses
/// the plan instead of dropping its captures.
pub fn assert_transport_refused(case: &Case, id: &str) {
    use pietto_plan::_project::project_sql_plan_portable::{
        PortableRaise, RuntimeIssue, TransportError, build_project_sql_plan_portable,
    };
    match build_project_sql_plan_portable(&case.ast, &case.checked, None, None, None) {
        Err(PortableRaise::Transport(TransportError { issue })) => {
            assert_eq!(issue, RuntimeIssue::UnsupportedValue, "{id}");
        }
        Err(PortableRaise::Other(raised)) => panic!("{id}: {raised:?}"),
        Ok(_) => panic!("{id}: the plan transport accepted captures"),
    }
}
