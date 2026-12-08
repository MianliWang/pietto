//! Differential test of `build_compiled_result_body` (py `project_sql_emission_results.py:1083`)
//! against the oracle.
//!
//! `tests/fixtures/compiled_result_body.jsonl` (`tools/emit/dump_compiled_result_body.py`, cut to
//! its first payloads) holds golden bundle payloads and every oracle call over them, plus each
//! call under the dump's mutations (DISTINCT, LIMIT, ordering, outputs, order reads, family);
//! `PIETTO_COMPILED_RESULT_BODY=<file>` runs a full dump instead. Each call rebuilds the
//! compiled plan and its verification from the payload, the input columns and order reads from
//! the dumped realizations (the producer and definition are pass-through stand-ins), and compares
//! the summary lines or the raised class and category.

#![allow(clippy::arc_with_non_send_sync)] // the plan and emission types are not Send/Sync

use std::collections::HashMap;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{
    CompiledBlock, CompiledSubject, OrCompiled, RowBody, RowCarryColumn, RowColumn, RowNamedUse,
    SQLSymbol, Scan, Unit,
};
use pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission;
use pietto_emit::_project::project_sql_emission_results::{
    PortObject, RowResultBody, build_compiled_result_body,
};
use pietto_emit::_project::project_sql_emission_rows::{PlanRef, Realization, StageColumn};
use pietto_emit::_project::project_sql_emission_scopes::{ScopeDefinition, ScopeUse};
use pietto_emit::_project::project_sql_emission_values::{CompiledValuesSubject, ValuesBody};
use pietto_emit::ports::CompletionPortImpl;
use pietto_plan::_project::project_sql_plan::{CompiledSQLPlan, build_compiled_sql_plan};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStageKind;
use pietto_plan::_project::project_sql_plan_verification::{
    CompiledSQLPlanVerification, verify_compiled_sql_plan,
};
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, Record, SchemaError, Value as RecordValue, content_pin, decode, encode,
    fields_of,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::project_completed_semantics::derive_compiled_semantics;
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use pietto_project_core::ports::DescriptionCheck;
use pietto_project_core::py::BoolOrStr;
use pietto_qbir::_project::project_query_block_ir::build_compiled_query_block_ir;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

/// The description was verified by the oracle's loader; the check is not under test here.
struct Accepted;
impl DescriptionCheck for Accepted {
    fn verify_description(&self, _: &Description) -> Result<(), SchemaError> {
        Ok(())
    }
}

fn get<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(k) if k.as_str() == Some(name)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn has(value: &Value, name: &str) -> bool {
    let Value::Object(pairs) = value else {
        return false;
    };
    pairs
        .iter()
        .any(|(key, _)| matches!(key, Key::Str(k) if k.as_str() == Some(name)))
}

fn text(value: &Value) -> String {
    let Value::Str(s) = value else { panic!("str") };
    s.as_str().expect("utf-8").to_owned()
}

fn int(value: &Value) -> i64 {
    let Value::Int(i) = value else { panic!("int") };
    i.decimal_unlimited().parse().expect("i64")
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("array")
    };
    items
}

fn dict(value: &Value) -> indexmap::IndexMap<String, Value> {
    let Value::Object(pairs) = value else {
        panic!("dict")
    };
    pairs
        .iter()
        .map(|(k, v)| match k {
            Key::Str(k) => (k.as_str().expect("utf-8").to_owned(), v.clone()),
            other => panic!("key {other:?}"),
        })
        .collect()
}

/// The dump's `realization(r)` (None for null).
fn realization(value: &Value) -> Option<Arc<Realization>> {
    if matches!(value, Value::Null) {
        return None;
    }
    let proven = match get(value, "proven") {
        Value::Null => None,
        pair => Some((int(&items(pair)[0]), int(&items(pair)[1]))),
    };
    let nullable = match get(value, "nullable") {
        Value::Bool(flag) => BoolOrStr::Bool(*flag),
        other => BoolOrStr::Str(text(other)),
    };
    let mut r = Realization::new(
        &text(get(value, "tag")),
        dict(get(value, "storage")),
        nullable,
        dict(get(value, "domain")),
        proven,
    );
    r.binding = matches!(get(value, "binding"), Value::Bool(true));
    r.obligation = match get(value, "obligation") {
        Value::Null => None,
        other => Some(text(other)),
    };
    Some(Arc::new(r))
}

fn stage_column(position: i64, name: &str, terminal: PlanRef, real: &Value) -> Arc<StageColumn> {
    let blank = Arc::new(Realization::new(
        "Int",
        Default::default(),
        BoolOrStr::Bool(false),
        Default::default(),
        None,
    ));
    let mut column = StageColumn::new(position, name, terminal, blank);
    column.realization = realization(real);
    Arc::new(column)
}

fn plan_of(raw: &str) -> (Arc<CompiledSQLPlan>, Arc<CompiledSQLPlanVerification>) {
    let port = CompletionPortImpl;
    let description = decode(raw.as_bytes()).expect("golden payload decodes");
    let pin = content_pin(&encode(&description).expect("encode")).expect("pin");
    let (producer, compatibility) = (
        description.producer.clone(),
        description.compatibility.clone(),
    );
    let root = Arc::new(
        CompiledProjectInput::new(
            Arc::new(description),
            pin,
            producer,
            compatibility,
            Arc::new(Accepted),
        )
        .expect("root"),
    );
    let completed = derive_compiled_semantics(&port, &root, &[], None).expect("derive");
    let ir = build_compiled_query_block_ir(&completed).expect("ir");
    let plan = build_compiled_sql_plan(&port, &ir).expect("plan");
    let verification = verify_compiled_sql_plan(&port, &plan).expect("verify");
    (plan, verification)
}

fn reference(kind: &str, position: i64) -> Arc<CompiledIRReference> {
    Arc::new(CompiledIRReference {
        scope: pietto_project_core::py::Object,
        kind: kind.to_owned(),
        position,
    })
}

/// Pass-through stand-ins: the definition and a producer the body only keeps.
fn stand_ins(plan: &CompiledSQLPlan) -> (Arc<ScopeDefinition>, Arc<RowBody>) {
    let definition = Arc::new(ScopeDefinition {
        original: OrCompiled::Compiled(plan.definitions[0].clone()),
        terminals: Vec::new(),
    });
    let symbol = SQLSymbol::new(0, reference("values", 0), "t0");
    let values = Arc::new(ValuesBody {
        definition: definition.clone(),
        body: OrCompiled::Compiled(Arc::new(CompiledValuesSubject {
            r#ref: reference("values", 0),
        })),
        index: 0,
        columns: Vec::new(),
        rows: Vec::new(),
        terminals: Vec::new(),
        r#final: false,
        symbol: None,
        cte_columns: Vec::new(),
        scope: symbol.clone(),
        predicate: (),
        aggregation: (),
        window: (),
        function: None,
        arguments: Vec::new(),
    });
    let subject = Arc::new(CompiledSubject {
        r#ref: reference("use", 0),
    });
    let producer = Arc::new(RowBody {
        definition: definition.clone(),
        block: OrCompiled::Compiled(Arc::new(CompiledBlock {
            r#ref: reference("row", 0),
            kind: ProjectSQLStageKind::Projection,
        })),
        index: 0,
        scan: Scan::Named(Arc::new(RowNamedUse {
            body: Unit::Values(values),
            r#use: OrCompiled::Compiled(subject.clone()),
            symbol,
            binding: Arc::new(ScopeUse {
                original: OrCompiled::Compiled(subject),
                producer: definition.clone(),
                consumer: definition.clone(),
                bindings: Vec::new(),
            }),
        })),
        columns: Vec::new(),
        terminals: Vec::new(),
        predicate: None,
        r#final: false,
        symbol: None,
        cte_columns: Vec::new(),
        aggregation: None,
        window: None,
        laterals: Vec::new(),
    });
    (definition, producer)
}

/// The dump's mutation of the result record.
fn mutated(record: &Record, mutation: Option<&str>) -> Record {
    let mut record = record.clone();
    let ordering = record.get("ordering").expect("ordering").clone();
    let outputs = record.get("outputs").expect("outputs").clone();
    let fields = fields_of("result").expect("result fields");
    let mut set = |name: &str, value: RecordValue| {
        let at = fields.iter().position(|f| *f == name).expect("field");
        record.values[at] = value;
    };
    match mutation {
        None | Some("reads-1") | Some("family") => {}
        Some("limit=-1") => set("limit", RecordValue::Int(-1)),
        Some("limit=True") => set("limit", RecordValue::Bool(true)),
        Some("limit=5") => set("limit", RecordValue::Int(5)),
        Some("distinct=1") => set("distinct", RecordValue::Int(1)),
        Some("distinct=True") => set("distinct", RecordValue::Bool(true)),
        Some("distinct=False") => set("distinct", RecordValue::Bool(false)),
        Some("direction=up") => {
            let mut items = ordering.tuple().expect("tuple").to_vec();
            let first = items[0].tuple().expect("pair")[0].clone();
            items[0] = RecordValue::Tuple(vec![first, RecordValue::Str("up".to_owned())]);
            set("ordering", RecordValue::Tuple(items));
        }
        Some("outputs-1") => {
            let mut items = outputs.tuple().expect("tuple").to_vec();
            items.pop();
            set("outputs", RecordValue::Tuple(items));
        }
        Some("empty") => {
            set("distinct", RecordValue::Bool(false));
            set("limit", RecordValue::None);
            set("ordering", RecordValue::Tuple(Vec::new()));
        }
        Some(other) => panic!("mutation {other}"),
    }
    record
}

fn r(item: &PlanRef) -> String {
    match item {
        PlanRef::Compiled(r) => format!("{}:{}", r.kind, r.position),
        PlanRef::Project(_) => "project".to_owned(),
    }
}

/// The dump's `summary(body, extra)`.
fn summary(body: &RowResultBody, extra: &[Arc<CompiledIRReference>]) -> Vec<String> {
    use pietto_emit::py::ResultColumnOrResultGroupColumn as R;
    let title = |flag: bool| if flag { "True" } else { "False" };
    let boundaries: Vec<String> = (body.boundaries.iter())
        .map(|b| {
            let OrCompiled::Compiled(b) = b else {
                panic!("a compiled boundary")
            };
            let value = b.value.map_or("None".to_owned(), |v| v.to_string());
            format!("{}:{}/{value}", b.r#ref.kind, b.r#ref.position)
        })
        .collect();
    let mut lines = vec![
        format!(
            "index={} final={} terminals={} boundaries={}",
            body.index,
            title(body.r#final),
            body.terminals.len(),
            boundaries.join(",")
        ),
        format!(
            "extra={}",
            (extra.iter().map(|e| format!("{}:{}", e.kind, e.position)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    ];
    if let Some(d) = &body.distinct {
        let fields: Vec<String> = (d.fields.iter())
            .map(|f| {
                let OrCompiled::Compiled(f) = f else {
                    panic!("a compiled field")
                };
                format!(
                    "{}<{}/{}",
                    r(&f.r#ref.clone().into()),
                    r(&f.source.plan_ref()),
                    f.ordinal
                )
            })
            .collect();
        lines.push(format!(
            "distinct={} boundary={} fields={}",
            r(&d.distinct.r#ref()),
            r(&d.boundary.r#ref()),
            fields.join(",")
        ));
    }
    if let Some(o) = &body.order {
        let items: Vec<String> = (o.items.iter())
            .map(|i| {
                format!(
                    "{}/{}/{}/{}/{}/{}/{}/{}",
                    i.position,
                    r(&i.item.r#ref()),
                    r(&i.expression.r#ref()),
                    r(&i.r#use.as_ref().expect("a use").r#ref()),
                    r(&i.port.plan_ref()),
                    i.direction,
                    i.nulls.as_deref().unwrap_or("None"),
                    i.carrier
                )
            })
            .collect();
        lines.push(format!(
            "order={} boundary={} carrier={} items={}",
            r(&o.order.r#ref()),
            r(&o.boundary.r#ref()),
            o.carrier,
            items.join(",")
        ));
    }
    if let Some(l) = &body.limit {
        lines.push(format!(
            "limit={} boundary={} value={}",
            r(&l.limit.r#ref()),
            r(&l.boundary.r#ref()),
            l.value
        ));
    }
    for column in &body.columns {
        let R::ResultColumn(c) = column else {
            panic!("a result column")
        };
        let stages: Vec<String> = (c.stages.iter())
            .map(|s| {
                format!(
                    "{}/{}/{}/{}",
                    r(&s.boundary.r#ref()),
                    r(&s.input_port.plan_ref()),
                    r(&s.output_port.plan_ref()),
                    s.quotient_field
                        .as_ref()
                        .map_or("-".to_owned(), |q| r(&q.r#ref()))
                )
            })
            .collect();
        lines.push(format!(
            "col {} export={} projection={} output={} label={} stages={}",
            c.ordinal,
            r(&c.export.plan_ref()),
            r(&c.projection_port.plan_ref()),
            r(&c.output.plan_ref()),
            c.label,
            stages.join(";")
        ));
    }
    lines
}

fn cell(
    call: &Value,
    plan: &Arc<CompiledSQLPlan>,
    verification: &Arc<CompiledSQLPlanVerification>,
) -> Option<String> {
    let request = CompiledPreparedEmission {
        verification: verification.clone(),
        accepted_bytes: Vec::new(),
        normalized_bytes: Vec::new(),
        family: text(get(call, "family")),
        release: String::new(),
        sources: Vec::new(),
        premises: Vec::new(),
        bindings: Vec::new(),
        origin_subjects: Default::default(),
        scalar_meaning: None,
        report: None,
    };
    let at = items(get(call, "record"));
    let address = Address::new(&text(&at[0]), int(&at[1]));
    let records = &verification.completed.root.records;
    let mutation = match get(call, "mutation") {
        Value::Null => None,
        other => Some(text(other)),
    };
    let record = mutated(&records[&address], mutation.as_deref());
    let columns: Vec<RowColumn> = (items(get(call, "columns")).iter())
        .map(|c| {
            assert_eq!(text(get(c, "cls")), "RowCarryColumn", "a carried column");
            let ordinal = int(get(c, "ordinal"));
            let export = items(get(c, "export"));
            let port = plan.ports[&Address::new(&text(&export[0]), int(&export[1]))].clone();
            let terminal: PlanRef = port.r#ref.clone().into();
            let label = text(get(c, "label"));
            RowColumn::Carry(Arc::new(RowCarryColumn {
                ordinal,
                export: PortObject::Compiled(port),
                input_port: terminal.clone(),
                read: stage_column(ordinal, &label, terminal.clone(), get(c, "read")),
                symbol: SQLSymbol::new(ordinal, terminal.clone(), label.clone()),
                label: label.clone(),
                column: stage_column(ordinal, &label, terminal, get(c, "real")),
            }))
        })
        .collect();
    let reads: Vec<Arc<StageColumn>> = (items(get(call, "reads")).iter().enumerate())
        .map(|(i, real)| stage_column(i as i64, "o", reference("read", i as i64).into(), real))
        .collect();
    let (definition, producer) = stand_ins(plan);
    let scan_symbol = SQLSymbol::new(0, reference("row", 0), "t0");
    let symbol = SQLSymbol::new(1, reference("result", 0), "p1");
    let cte = vec![SQLSymbol::new(0, reference("port", 0), "c0")];
    let actual = build_compiled_result_body(
        &request,
        &definition,
        &record,
        int(get(call, "index")),
        &producer,
        &columns,
        &scan_symbol,
        Some(symbol.clone()),
        cte.clone(),
        &reads,
    );
    let expected = get(call, "out");
    match (actual, expected) {
        (Ok((body, extra)), Value::Array(lines)) => {
            let lines: Vec<String> = lines.iter().map(text).collect();
            let mine = summary(&body, &extra);
            let kept = Arc::ptr_eq(&body.scan.body, &producer)
                && Arc::ptr_eq(&body.definition, &definition)
                && Arc::ptr_eq(&body.scan.symbol, &scan_symbol)
                && body
                    .symbol
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, &symbol))
                && body.cte_columns.len() == 1
                && Arc::ptr_eq(&body.cte_columns[0], &cte[0])
                && (body.terminals.iter().zip(&columns))
                    .all(|(t, c)| matches!(t, PortObject::Column(t) if Arc::ptr_eq(t, c.column())));
            if mine != lines {
                Some(format!("\n  rust:   {mine:?}\n  oracle: {lines:?}"))
            } else if !kept {
                Some("pass-through identity".to_owned())
            } else {
                None
            }
        }
        (Err(error), expected) if has(expected, "exc") => {
            let mine = match &error {
                SchemaError::Compiled(c) => format!("CompiledError {}", c.0),
                SchemaError::Python(name) | SchemaError::Raised(name, _) => (*name).to_owned(),
            };
            let theirs = match has(expected, "category") {
                true => format!("CompiledError {}", text(get(expected, "category"))),
                false => text(get(expected, "exc")),
            };
            (mine != theirs).then(|| format!("{mine} != {theirs}"))
        }
        (Ok(_), expected) => Some(format!("ok != {expected:?}")),
        (Err(error), _) => Some(format!("{error:?} != ok")),
    }
}

#[test]
fn compiled_result_body_matches_the_oracle() {
    let fixture = match std::env::var("PIETTO_COMPILED_RESULT_BODY") {
        Ok(path) => std::fs::read_to_string(path).expect("dump"),
        Err(_) => include_str!("fixtures/compiled_result_body.jsonl").to_owned(),
    };
    let mut plans = HashMap::new();
    let (mut checked, mut mismatched) = (0, Vec::new());
    for (index, line) in fixture.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("fixture line");
        let pid = int(get(&record, "pid"));
        if has(&record, "payload") {
            plans.insert(pid, plan_of(&text(get(&record, "payload"))));
            continue;
        }
        let (plan, verification) = &plans[&pid];
        checked += 1;
        if let Some(problem) = cell(&record, plan, verification) {
            mismatched.push(format!("{index}: {problem}"));
        }
    }
    println!("{} / {checked} calls equal", checked - mismatched.len());
    assert!(checked > 0, "no calls");
    assert!(
        mismatched.is_empty(),
        "{} of {checked} calls differ:\n{}",
        mismatched.len(),
        mismatched.join("\n")
    );
}
