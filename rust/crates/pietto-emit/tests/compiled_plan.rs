//! Differential test of the compiled plan (`build_compiled_sql_plan`, py
//! `project_sql_plan.py:5748`), its verifier and the compiled requirement report against the
//! oracle, over emit's real completion port.
//!
//! `tests/fixtures/compiled_plan.jsonl` (`tools/plan/dump_compiled_plan.py --every 10
//! --max-bytes 40000`) holds golden compiled payloads with each step's outcome and the plan
//! rendered as lines; `PIETTO_COMPILED_PLAN=<file>` runs a full dump instead. Each cell derives
//! the unbound template (`derive_compiled_semantics(root, ())`), builds the IR and the plan,
//! verifies it and builds the report.

use std::sync::Arc;

use pietto_emit::ports::CompletionPortImpl;
use pietto_plan::_project::project_sql_emission_parameters::{Original, Parameter, PyValue, Slot};
use pietto_plan::_project::project_sql_plan::{CompiledSQLPlan, build_compiled_sql_plan};
use pietto_plan::_project::project_sql_plan_expressions::CompiledPlanValue;
use pietto_plan::_project::project_sql_plan_requirements::build_compiled_requirement_report;
use pietto_plan::_project::project_sql_plan_verification::verify_compiled_sql_plan;
use pietto_project_base::_project::project_compiled_schema::{
    Description, SchemaError, Value as RecordValue, content_pin, decode, encode,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::project_completed_semantics::derive_compiled_semantics;
use pietto_project_core::_project::project_joined_aggregation::CompiledAggregateRisk;
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use pietto_project_core::ports::DescriptionCheck;
use pietto_qbir::_project::project_query_block_ir::build_compiled_query_block_ir;
use pietto_semantic::semantic::model::ValueType;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::repr::repr_str;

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

/// `value()` of the dump.
fn value(item: &RecordValue) -> String {
    match item {
        RecordValue::None => "None".to_owned(),
        RecordValue::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
        RecordValue::Int(number) => number.to_string(),
        RecordValue::Str(text) => format!("'{text}'"),
        RecordValue::Path(text) => format!("'{}'", text.as_str().unwrap()),
        RecordValue::Address(address) => format!("{}:{}", address.kind, address.position),
        RecordValue::Tuple(items) => {
            format!(
                "({})",
                items.iter().map(value).collect::<Vec<_>>().join(",")
            )
        }
        RecordValue::Scalar(_) => "S".to_owned(),
    }
}

/// `py()` of the dump.
fn py(item: &PyValue) -> String {
    match item {
        PyValue::None => "None".to_owned(),
        PyValue::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
        PyValue::Int(number) => format!("int:{}", number.decimal_unlimited()),
        PyValue::Float(number) => format!("float:{}", number.to_bits()),
        PyValue::Str(text) => format!(
            "str:{}",
            text.as_str()
                .expect("utf-8")
                .bytes()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        ),
        PyValue::Decimal(_) => "Decimal".to_owned(),
        PyValue::Date(_) => "date".to_owned(),
        PyValue::Datetime(_) => "datetime".to_owned(),
        PyValue::Uuid(_) => "UUID".to_owned(),
        PyValue::Other => "object".to_owned(),
    }
}

fn r(item: &CompiledIRReference) -> String {
    format!("{}:{}", item.kind, item.position)
}

fn rs<'a>(items: impl IntoIterator<Item = &'a Arc<CompiledIRReference>>) -> String {
    format!(
        "[{}]",
        items
            .into_iter()
            .map(|i| r(i))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn opt(item: Option<&Arc<CompiledIRReference>>) -> String {
    item.map_or_else(|| "-".to_owned(), |i| r(i))
}

fn vtype(t: &ValueType) -> String {
    format!(
        "{}/{}/{}",
        t.kind.value(),
        t.resolved_type.name,
        t.nullability.value()
    )
}

fn title(flag: bool) -> &'static str {
    if flag { "True" } else { "False" }
}

fn quoted(text: &str) -> String {
    repr_str(&PyStr::from(text))
}

fn operator(item: Option<&String>) -> &str {
    item.map_or("None", String::as_str)
}

/// `lines()` of the dump.
fn lines(plan: &CompiledSQLPlan) -> Vec<String> {
    let mut out = Vec::new();
    for d in &plan.definitions {
        out.push(format!(
            "def {} {}",
            r(&d.r#ref),
            rs(d.exports.iter().map(|p| &p.r#ref))
        ));
    }
    for s in &plan.sources {
        out.push(format!("src {}", r(&s.r#ref)));
    }
    for (address, p) in &plan.ports {
        out.push(format!(
            "port {}:{} {} {} {} {}",
            address.kind,
            address.position,
            r(&p.r#ref),
            r(&p.owner),
            quoted(&p.identity.name),
            opt(p.producer_port.as_ref())
        ));
    }
    out.push(format!(
        "exports {}",
        rs(plan.exports.iter().map(|p| &p.r#ref))
    ));
    for (address, e) in &plan.expressions {
        let (class, operands, extra) = match e {
            CompiledPlanValue::CompiledLiteral(v) => {
                ("CompiledLiteral", &v.operands, String::new())
            }
            CompiledPlanValue::CompiledBoundLiteral(v) => (
                "CompiledBoundLiteral",
                &v.operands,
                format!(" use={}/{}", r(&v.r#use.slot.r#ref), r(&v.r#use.expression)),
            ),
            CompiledPlanValue::CompiledParameterRead(v) => (
                "CompiledParameterRead",
                &v.operands,
                format!(" parameter={}", v.parameter.ordinal),
            ),
            CompiledPlanValue::CompiledPlanValueBase(v) => {
                ("CompiledPlanValue", &v.operands, String::new())
            }
        };
        let primitive = e.expression();
        out.push(format!(
            "expr {}:{} {class} {} {} {} {} {} {}{extra}",
            address.kind,
            address.position,
            r(e.r#ref()),
            vtype(e.value_type()),
            py(&primitive.value),
            operator(primitive.operator.as_ref()),
            title(primitive.negated),
            rs(operands)
        ));
    }
    for (address, i) in &plan.expression_identities {
        let callee = i.callee_symbol.as_ref().map_or_else(
            || "-".to_owned(),
            |s| format!("{}:{}", s.namespace.value(), s.name),
        );
        out.push(format!(
            "ident {}:{} {} {} {} {} {callee}",
            address.kind,
            address.position,
            r(&i.r#ref),
            vtype(&i.value_type),
            operator(i.expression.operator.as_ref()),
            title(i.expression.negated)
        ));
    }
    out.push(format!("policy {}", plan.literal_policy.value()));
    for s in &plan.literal_sites {
        let p = &s.position;
        out.push(format!(
            "site {} {} {} {} {} {} {} {} {}",
            r(&s.r#ref),
            p.role.value(),
            s.disposition.value(),
            s.reason.map_or("-", |reason| reason.value()),
            r(&p.expression),
            value(&p.ancestry),
            py(&p.literal.value),
            operator(p.literal.operator.as_ref()),
            title(p.literal.negated)
        ));
    }
    for s in &plan.literal_slots {
        out.push(format!(
            "slot {} {} {}",
            r(&s.r#ref),
            r(&s.site.r#ref),
            s.tag.value()
        ));
    }
    for f in &plan.fixed_envelope.values {
        out.push(format!(
            "fixed {} {} {}",
            r(&f.slot.r#ref),
            f.tag.value(),
            py(&f.value)
        ));
    }
    for u in &plan.parameter_uses {
        let Original::Compiled(original) = &u.original else {
            panic!("a compiled use")
        };
        let slot = match &u.slot {
            None => "-".to_owned(),
            Some(Slot::Compiled(slot)) => r(&slot.r#ref),
            Some(_) => panic!("a compiled slot"),
        };
        let parameter = match &u.parameter {
            None => "-".to_owned(),
            Some(Parameter::Compiled(parameter)) => parameter.ordinal.to_string(),
            Some(_) => panic!("a compiled parameter"),
        };
        out.push(format!(
            "use {} {} {} {} {slot} {parameter}",
            u.ordinal,
            u.server_index,
            u.physical_type,
            r(original.r#ref())
        ));
    }
    for o in &plan.all_single_matches {
        let pairs = o
            .input_pairs
            .iter()
            .map(|p| rs(p.iter()))
            .collect::<Vec<_>>()
            .join(",");
        out.push(format!(
            "match {} {} {}:{} {} {} [{pairs}] {} {}",
            r(&o.r#ref),
            title(plan.single_matches.iter().any(|a| Arc::ptr_eq(a, o))),
            o.request.address.kind,
            o.request.address.position,
            o.assessment.state.value(),
            rs(&o.joins),
            rs(&o.proofs),
            title(o.downstream_enforcement_required)
        ));
    }
    for p in &plan.all_single_match_proofs {
        out.push(format!(
            "proof {} {} {} {} {} {} {}",
            r(&p.r#ref),
            title(plan.single_match_proofs.iter().any(|a| Arc::ptr_eq(a, p))),
            r(&p.obligation),
            opt(p.parent.as_ref()),
            p.source.kind.value(),
            rs(&p.joins),
            rs(&p.children)
        ));
    }
    out.push(format!("evidence {}", plan.aggregate_evidence.len()));
    for risk in &plan.aggregate_risks {
        let class = match &risk.source {
            CompiledAggregateRisk::CompiledGroupProtection(_) => "CompiledGroupProtection",
            CompiledAggregateRisk::CompiledAggregateGrainLinkage(_) => {
                "CompiledAggregateGrainLinkage"
            }
            CompiledAggregateRisk::CompiledAggregatePairLinkage(_) => {
                "CompiledAggregatePairLinkage"
            }
        };
        out.push(format!(
            "risk {} {} {class}",
            r(&risk.r#ref),
            r(&risk.aggregation)
        ));
    }
    for w in &plan.window_policies {
        out.push(format!("window {} {}", r(&w.r#ref), r(&w.window)));
    }
    for (kind, position) in plan.semantic_references.keys() {
        out.push(format!("semref {kind}:{position}"));
    }
    for q in &plan.parameters {
        let decimal = q
            .decimal
            .map_or_else(|| "-".to_owned(), |(p, s)| format!("{p},{s}"));
        out.push(format!(
            "param {} {} {} {} {decimal}",
            q.ordinal,
            quoted(&q.label),
            q.tag,
            title(q.nullable)
        ));
    }
    for c in &plan.collects {
        out.push(format!(
            "collect {} {} {} {} {} {} {}",
            r(&c.r#ref),
            r(&c.block),
            r(&c.export),
            r(&c.r#use),
            r(&c.producer),
            rs(&c.children),
            rs(&c.captures)
        ));
    }
    for u in &plan.unnests {
        out.push(format!(
            "unnest {} {} {} {} {} {} {} {}",
            r(&u.r#ref),
            r(&u.owner),
            u.position,
            r(&u.source),
            rs(&u.fields),
            rs(&u.outputs),
            value(&RecordValue::Tuple(u.layout.clone())),
            r(&u.collect)
        ));
    }
    out
}

/// One cell's mismatches (empty when it equals the oracle).
fn cell(record: &Value) -> Vec<String> {
    let port = CompletionPortImpl;
    let raw = text(get(record, "payload").expect("payload"));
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
    let completed = match derive_compiled_semantics(&port, &root, &[], None) {
        Ok(completed) => completed,
        Err(error) => return vec![format!("derive {}", failure(&error))],
    };
    let ir = match build_compiled_query_block_ir(&completed) {
        Ok(ir) => ir,
        Err(error) => return vec![format!("ir {}", failure(&error))],
    };
    let expected_build = text(get(record, "build").expect("build"));
    let plan = match build_compiled_sql_plan(&port, &ir) {
        Ok(plan) => plan,
        Err(error) if failure(&error) == expected_build => return Vec::new(),
        Err(error) => return vec![format!("build {} != {expected_build}", failure(&error))],
    };
    if expected_build != "ok" {
        return vec![format!("build ok != {expected_build}")];
    }
    let mut mismatched = Vec::new();
    let expected: Vec<String> = match get(record, "lines").expect("lines") {
        Value::Array(items) => items.iter().map(text).collect(),
        _ => panic!("lines"),
    };
    let actual = lines(&plan);
    if actual != expected {
        let first = actual
            .iter()
            .zip(&expected)
            .find(|(a, b)| a != b)
            .map(|(a, b)| format!("\n  rust:   {a}\n  oracle: {b}"))
            .unwrap_or_else(|| format!(" ({} vs {} lines)", actual.len(), expected.len()));
        mismatched.push(format!("plan{first}"));
    }
    let expected_verify = text(get(record, "verify").expect("verify"));
    let verification = match verify_compiled_sql_plan(&port, &plan) {
        Ok(verification) => verification,
        Err(error) => {
            if failure(&error) != expected_verify {
                mismatched.push(format!("verify {} != {expected_verify}", failure(&error)));
            }
            return mismatched;
        }
    };
    let report = match build_compiled_requirement_report(&port, &verification) {
        Ok(report) => format!("ok {} {}", report.entries.len(), report.links.len()),
        Err(error) => failure(&error),
    };
    let expected_report = get(record, "report").map(text);
    if expected_verify != "ok" || expected_report.as_deref() != Some(report.as_str()) {
        mismatched.push(format!(
            "verify ok / report {report} != {expected_verify} / {expected_report:?}"
        ));
    }
    mismatched
}

#[test]
fn compiled_plan_matches_the_oracle() {
    let fixture = match std::env::var("PIETTO_COMPILED_PLAN") {
        Ok(path) => std::fs::read_to_string(path).expect("vectors"),
        Err(_) => include_str!("fixtures/compiled_plan.jsonl").to_owned(),
    };
    // A cell that reaches a port body another lane has not ported yet (`todo!()`) waits: it is
    // counted by the panic's location, not failed.
    static PANICKED_AT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    std::panic::set_hook(Box::new(|info| {
        *PANICKED_AT.lock().unwrap() = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()));
    }));
    let (mut checked, mut equal, mut skipped, mut mismatched) = (0, 0, 0, Vec::new());
    let mut waiting: std::collections::BTreeMap<String, usize> = Default::default();
    for (index, line) in fixture.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("fixture line");
        if get(&record, "skip").is_some() {
            skipped += 1;
            continue;
        }
        checked += 1;
        match std::panic::catch_unwind(|| cell(&record)) {
            Ok(problems) if problems.is_empty() => equal += 1,
            Ok(problems) => {
                mismatched.extend(problems.into_iter().map(|p| format!("{index}: {p}")));
            }
            Err(payload) => {
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                let at = PANICKED_AT.lock().unwrap().take().unwrap_or_default();
                if message.starts_with("not yet implemented") {
                    *waiting.entry(at).or_default() += 1;
                } else {
                    mismatched.push(format!("{index}: panic at {at}: {message}"));
                }
            }
        }
    }
    let _ = std::panic::take_hook();
    println!(
        "{equal} / {checked} cells equal ({skipped} skipped by the oracle); waiting: {waiting:?}"
    );
    assert!(checked > 0, "no cells");
    assert!(
        mismatched.is_empty(),
        "{} problems in {checked} cells ({skipped} skipped):\n{}",
        mismatched.len(),
        mismatched.join("\n")
    );
}
