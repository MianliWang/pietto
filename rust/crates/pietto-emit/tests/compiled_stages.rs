//! Differential test of the compiled stage builders (`build_compiled_stage` of
//! `project_sql_emission_aggregation`, py line 2672, and `project_sql_emission_windows`, py line
//! 1675, with `compiled_specification`, py line 1592) over the compiled plan, against the oracle.
//!
//! `tests/fixtures/compiled_stages.jsonl` (`tools/emit2/dump_compiled_stages.py`) holds each
//! golden compiled payload with an aggregate or window record and one rendered line per record.
//! Each cell builds the plan as `compiled_plan.rs` does and gives each record the dump's
//! synthetic inputs in the lowering's shape: every value is an SQLStageReference over one fresh
//! `r{i}` column (terminal and port: the value's own reference; realization: its fact's), and a
//! window's reads are such columns for every read record of its input use.

// The emission nodes hold plan objects with interior mutability, as the crate's own `Arc`s do.
#![allow(clippy::arc_with_non_send_sync)]

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_emit::_project::project_sql_emission_aggregation::{
    self as grouping, AggregateOrigin, AggregateStage, CompiledAggregateArgument, CompiledArgument,
};
use pietto_emit::_project::project_sql_emission_ast::{
    HasPlanRef, OrCompiled, RowColumn, SQLSymbol,
};
use pietto_emit::_project::project_sql_emission_rows::{
    PlanRef, RowOriginal, RowValue, SQLStageReference, StageColumn,
};
use pietto_emit::_project::project_sql_emission_windows::{
    self as windowing, WindowColumn, WindowSpecification, WindowStage,
};
use pietto_emit::ports::CompletionPortImpl;
use pietto_plan::_project::project_sql_plan::{CompiledSQLPlan, build_compiled_sql_plan};
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, SchemaError, Value as RecordValue, content_pin, decode, encode,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::project_completed_semantics::derive_compiled_semantics;
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use pietto_project_core::ports::{DescriptionCheck, Realization};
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

fn get<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(k) if k.as_str() == Some(name)))
        .map(|(_, v)| v)
}

fn text(value: &Value) -> String {
    let Value::Str(s) = value else { panic!("str") };
    s.as_str().expect("utf-8").to_owned()
}

fn failure(error: &SchemaError) -> String {
    match error {
        SchemaError::Compiled(error) => format!("CompiledError:{}", error.0),
        SchemaError::Python(name) | SchemaError::Raised(name, _) => (*name).to_owned(),
    }
}

fn cref(item: &CompiledIRReference) -> String {
    format!("{}:{}", item.kind, item.position)
}

fn plan_ref(item: &PlanRef) -> String {
    match item {
        PlanRef::Compiled(r) => cref(r),
        PlanRef::Project(_) => "project".to_owned(),
    }
}

/// `ref(x.ref)` of a compiled-path object.
fn oref<T, C: HasPlanRef>(item: &OrCompiled<T, C>) -> String {
    plan_ref(&item.compiled().plan_ref())
}

fn sym(item: Option<&Arc<SQLSymbol>>) -> String {
    item.map_or("-".to_owned(), |s| {
        format!("{}/{}/{}", s.position, plan_ref(&s.binding), s.name)
    })
}

fn opt(item: Option<&String>) -> String {
    item.map_or("-".to_owned(), Clone::clone)
}

fn title(flag: bool) -> &'static str {
    if flag { "True" } else { "False" }
}

fn realization(item: Option<&Arc<Realization>>) -> String {
    item.map_or("-".to_owned(), |item| {
        let nullable = match &item.nullable {
            BoolOrStr::Bool(flag) => title(*flag).to_owned(),
            BoolOrStr::Str(text) => text.clone(),
        };
        format!("{}/{nullable}", item.tag)
    })
}

fn column(item: &StageColumn) -> String {
    format!(
        "{}/{}/{}/{}/{}",
        item.position,
        item.name,
        plan_ref(&item.terminal),
        realization(item.realization.as_ref()),
        sym(item.scope.as_ref())
    )
}

fn value(item: Option<&RowValue>) -> String {
    match item {
        None => "-".to_owned(),
        Some(RowValue::SQLStageReference(r)) => format!("ref:{}", r.column.name),
        Some(_) => "other".to_owned(),
    }
}

fn refs(items: &[PlanRef]) -> String {
    items.iter().map(plan_ref).collect::<Vec<_>>().join(",")
}

fn aggregate_origin(origin: Option<&Arc<AggregateOrigin>>) -> String {
    let Some(origin) = origin else {
        return "-".to_owned();
    };
    format!(
        "{}/{}/{}/{}/{}/{}/{}",
        origin.kind,
        oref(&origin.aggregation),
        plan_ref(&origin.result),
        refs(&origin.inputs),
        origin.key.as_ref().map_or("-".to_owned(), oref),
        origin.aggregate.as_ref().map_or("-".to_owned(), oref),
        opt(origin.function.as_ref()),
    )
}

fn aggregate_line(columns: &[RowColumn], stage: &AggregateStage) -> String {
    let mut out = vec![format!(
        "stage={} mode={} empty={} keys={} values={}",
        oref(&stage.aggregation),
        stage.mode,
        stage.empty_input,
        stage.keys.len(),
        stage.values.len()
    )];
    for c in columns {
        match c {
            RowColumn::AggregateKey(c) => {
                let origin = c.column.aggregate.as_ref().expect("origin");
                out.push(format!(
                    "key {} export={} key={} input={} read={} sym={} label={} column={} \
                     origin={} same={} stage={}",
                    c.ordinal,
                    oref(&c.export),
                    oref(&c.key),
                    plan_ref(&c.input_port),
                    c.read.name,
                    sym(Some(&c.symbol)),
                    c.label,
                    column(&c.column),
                    aggregate_origin(Some(origin)),
                    title(origin.key.as_ref() == Some(&c.key)),
                    title(origin.aggregation == stage.aggregation),
                ));
            }
            RowColumn::AggregateValue(c) => {
                let origin = c.column.aggregate.as_ref().expect("origin");
                out.push(format!(
                    "value {} export={} aggregate={} function={} spelling={} distinct={} \
                     casts={}/{} argument={} delimiter={} order={} extra={} sym={} label={} \
                     column={} origin={} same={} stage={}",
                    c.ordinal,
                    oref(&c.export),
                    oref(&c.aggregate),
                    c.function,
                    c.spelling,
                    title(c.distinct),
                    opt(c.argument_cast.as_ref()),
                    opt(c.result_cast.as_ref()),
                    value(c.argument.as_ref()),
                    value(c.delimiter.as_ref()),
                    (c.order_by.iter())
                        .map(|o| format!("{}:{}", value(Some(&o.value)), o.direction))
                        .collect::<Vec<_>>()
                        .join(","),
                    (c.extra_arguments.iter())
                        .map(|e| value(Some(e)))
                        .collect::<Vec<_>>()
                        .join(","),
                    sym(Some(&c.symbol)),
                    c.label,
                    column(&c.column),
                    aggregate_origin(Some(origin)),
                    title(origin.aggregate.as_ref() == Some(&c.aggregate)),
                    title(origin.aggregation == stage.aggregation),
                ));
            }
            RowColumn::ResultGroup(_) => out.push("col ResultGroupColumn".to_owned()),
            _ => out.push("col other".to_owned()),
        }
    }
    out.join(" | ")
}

fn specification(spec: &WindowSpecification) -> String {
    let frame = spec.frame.as_ref().map_or("-".to_owned(), |f| {
        format!(
            "{}/{}:{}/{}:{}/{}",
            f.unit,
            f.start.0,
            f.start.1,
            f.end.0,
            f.end.1,
            f.exclusion.map_or("-", |e| e.value())
        )
    });
    format!(
        "parts={} orders={} frame={frame} sym={}",
        (spec.partitions.iter())
            .map(|(b, r)| format!("{}:{}", oref(b), r.name))
            .collect::<Vec<_>>()
            .join(","),
        (spec.orders.iter())
            .map(|o| format!(
                "{}:{}:{}:{}:{}",
                o.position,
                oref(&o.binding),
                o.read.name,
                o.direction,
                opt(o.nulls.as_ref())
            ))
            .collect::<Vec<_>>()
            .join(","),
        sym(spec.symbol.as_ref()),
    )
}

fn window_line(columns: &IndexMap<Address, Arc<WindowColumn>>, stage: &WindowStage) -> String {
    let mut out = vec![format!(
        "stage={} definitions={}",
        plan_ref(&stage.r#ref),
        stage.definitions.len()
    )];
    for d in &stage.definitions {
        out.push(format!(
            "def {} sym={} label={} use={} {}",
            d.index,
            sym(Some(&d.symbol)),
            d.label,
            oref(&d.named_use),
            specification(&d.specification)
        ));
    }
    for (address, c) in columns {
        let origin = c.column.window.as_ref().expect("origin");
        let window = c.window.compiled();
        out.push(format!(
            "col {}:{} {} export={} window={}/{} function={} args={} {} inputs={} sym={} \
             label={} column={} selected={} casts={}/{} origin={}/{}/{}/{}/{}/{}/{}",
            address.kind,
            address.position,
            c.ordinal,
            oref(&c.export),
            cref(&window.r#ref),
            window.policy.as_deref().map_or("-".to_owned(), cref),
            c.function,
            (c.arguments.iter())
                .map(|a| format!(
                    "{}:{}:{}:{}",
                    a.position,
                    a.role,
                    a.read.as_ref().map_or("-", |r| r.name.as_str()),
                    opt(a.literal.as_ref())
                ))
                .collect::<Vec<_>>()
                .join(","),
            specification(&c.specification),
            refs(&c.inputs),
            sym(Some(&c.symbol)),
            c.label,
            column(&c.column),
            title(c.selected),
            opt(c.argument_cast.as_ref()),
            opt(c.result_cast.as_ref()),
            origin.kind,
            plan_ref(&origin.result),
            refs(&origin.inputs),
            opt(origin.function.as_ref()),
            title(origin.selected),
            oref(origin.policy.as_ref().expect("policy")),
            title(origin.window == c.window),
        ));
    }
    out.push(format!(
        "stage_columns={}",
        (stage.columns.iter())
            .map(|c| c.ordinal.to_string())
            .collect::<Vec<_>>()
            .join(",")
    ));
    out.join(" | ")
}

fn plan_of(raw: &str) -> Arc<CompiledSQLPlan> {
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
    build_compiled_sql_plan(&port, &ir).expect("plan")
}

/// A record the lowering would not hand over (the dump's `Skip`).
struct Skip;

fn tuple(value: &RecordValue) -> &[RecordValue] {
    match value {
        RecordValue::Tuple(items) => items,
        _ => panic!("tuple"),
    }
}

/// One cell's lines, as the dump renders them.
fn lines(raw: &str) -> Vec<String> {
    let plan = plan_of(raw);
    let records = &plan.ir.completed.root.records;
    let facts: IndexMap<_, _> = (plan.ir.completed.facts.iter())
        .map(|f| (&*f.address, f))
        .collect();
    let counter = std::cell::Cell::new(0);
    let read_column = |address: &Address| -> Result<Arc<StageColumn>, Skip> {
        let fact = facts.get(address).ok_or(Skip)?;
        let realization = fact.realization.clone().ok_or(Skip)?;
        let reference = plan.references.get(address).ok_or(Skip)?;
        let i = counter.replace(counter.get() + 1);
        Ok(Arc::new(StageColumn::new(
            i,
            &format!("r{i}"),
            reference.clone().into(),
            realization,
        )))
    };
    let scalar = |value: &RecordValue| -> Result<RowValue, Skip> {
        let address = value.address().expect("an address");
        if address.kind == "parameter_read" {
            return Err(Skip);
        }
        let read = read_column(address)?;
        Ok(RowValue::SQLStageReference(Arc::new(SQLStageReference {
            original: RowOriginal::Compiled(plan.expressions[address].clone()),
            port: plan.references[address].clone().into(),
            realization: read.realization.clone().expect("a realization"),
            column: read,
            scope: None,
        })))
    };
    let at_record = |value: &RecordValue| &records[value.address().expect("an address")];
    let mut out = Vec::new();
    for (address, record) in records {
        let at = format!("{}:{}", address.kind, address.position);
        if address.kind == "aggregate" {
            counter.set(0);
            let built = (|| -> Result<Vec<CompiledAggregateArgument>, Skip> {
                let mut arguments = Vec::new();
                for output in tuple(record.get("outputs").expect("outputs")) {
                    let expression = at_record(at_record(output).get("source").expect("source"));
                    if expression.address.kind == "read" {
                        let logical = tuple(at_record(output).get("logical").expect("logical"));
                        if matches!(logical.first(), Some(RecordValue::Str(k)) if k == "collection")
                        {
                            return Err(Skip);
                        }
                        let value = scalar(&RecordValue::Address(expression.address.clone()))?;
                        arguments.push((Some(CompiledArgument::Value(value)), vec![], vec![]));
                        continue;
                    }
                    if expression.address.kind != "aggregate_value" {
                        return Err(Skip);
                    }
                    let children = tuple(expression.get("arguments").expect("arguments"));
                    let argument = match children.first() {
                        None => None,
                        Some(first) => Some(CompiledArgument::Value(scalar(first)?)),
                    };
                    let mut delimiters = Vec::new();
                    for child in children.iter().skip(1) {
                        delimiters.push(scalar(child)?);
                    }
                    let mut order_by = Vec::new();
                    for order in tuple(expression.get("order_by").expect("order_by")) {
                        let order = at_record(order);
                        let RecordValue::Str(direction) = order.get("direction").expect("dir")
                        else {
                            panic!("direction")
                        };
                        order_by.push((
                            scalar(order.get("value").expect("value"))?,
                            direction.clone(),
                        ));
                    }
                    arguments.push((argument, delimiters, order_by));
                }
                Ok(arguments)
            })();
            let Ok(arguments) = built else {
                out.push(format!("{at} skip"));
                continue;
            };
            match grouping::build_compiled_stage(&plan, record, &arguments) {
                Ok((columns, stage)) => {
                    out.push(format!("{at} {}", aggregate_line(&columns, &stage)))
                }
                Err(error) => out.push(format!("{at} raise {}", failure(&error))),
            }
        } else if address.kind == "window" {
            counter.set(0);
            let using = record.get("use").expect("use");
            let mut reads = IndexMap::new();
            let mut skipped = false;
            for (a, r) in records {
                if a.kind == "read" && r.get("use").ok() == Some(using) {
                    match read_column(a) {
                        Ok(read) => {
                            reads.insert((**a).clone(), read);
                        }
                        Err(Skip) => skipped = true,
                    }
                }
                if skipped {
                    break;
                }
            }
            let built = (!skipped).then(|| {
                let mut leaves = |_: &Address| {
                    skipped = true;
                    Err(SchemaError::Python("Skip"))
                };
                windowing::build_compiled_stage(&plan, record, &reads, &mut leaves)
            });
            match built {
                _ if skipped => out.push(format!("{at} skip")),
                Some(Ok((columns, stage))) => {
                    out.push(format!("{at} {}", window_line(&columns, &stage)))
                }
                Some(Err(error)) => out.push(format!("{at} raise {}", failure(&error))),
                None => unreachable!("skipped"),
            }
        }
    }
    out
}

#[test]
fn compiled_stages_match_the_oracle() {
    let fixture = include_str!("fixtures/compiled_stages.jsonl");
    let (mut checked, mut mismatched) = (0, Vec::new());
    for (index, line) in fixture.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("fixture line");
        let expected: Vec<String> = match get(&record, "lines").expect("lines") {
            Value::Array(items) => items.iter().map(text).collect(),
            _ => panic!("lines"),
        };
        let actual = lines(&text(get(&record, "payload").expect("payload")));
        checked += expected.len();
        for (a, e) in actual.iter().zip(&expected) {
            if a != e {
                mismatched.push(format!("{index}:\n  rust:   {a}\n  oracle: {e}"));
            }
        }
        if actual.len() != expected.len() {
            mismatched.push(format!(
                "{index}: {} vs {} lines",
                actual.len(),
                expected.len()
            ));
        }
    }
    println!("{checked} records checked");
    assert!(checked > 0, "no records");
    assert!(mismatched.is_empty(), "{}", mismatched.join("\n"));
}
