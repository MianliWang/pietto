//! Differential test of the compiled unit builders (`build_compiled_unit` of
//! `project_sql_emission_values`, py line 398, `project_sql_emission_sets`, py line 571, and
//! `project_sql_emission_joins`, py line 550) over the compiled plan, against the oracle.
//!
//! `tests/fixtures/compiled_units.jsonl` (`tools/emit2/dump_compiled_units.py`) holds each
//! golden compiled payload with a VALUES or table-function record and one rendered line per
//! record. Each cell builds the plan as `compiled_plan.rs` does, gives each record the
//! lowering's `ScopeDefinition` and renders the built body the same way. A SET record's
//! producers are the dump's synthetic ones (its scope uses as the lowering builds them, one
//! `r{i}` column per used port; the producer itself is only stored); a JOIN record's images are
//! built the same way, with no ON predicate.

// The emission nodes hold plan objects with interior mutability, as the crate's own `Arc`s do.
#![allow(clippy::arc_with_non_send_sync)]

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, Producer, SQLSymbol, Unit};
use pietto_emit::_project::project_sql_emission_joins::{self as joining, JoinBody, JoinOutput};
use pietto_emit::_project::project_sql_emission_rows::{PlanRef, StageColumn};
use pietto_emit::_project::project_sql_emission_scopes::{
    ScopeDefinition, ScopeUse, Terminal, TerminalBinding,
};
use pietto_emit::_project::project_sql_emission_sets::{self as setting, SetBody};
use pietto_emit::_project::project_sql_emission_values::{
    CompiledValuesSubject, ValuesBody, build_compiled_unit,
};
use pietto_emit::moved::_project::project_compiled_lowering::CompiledSubject;
use pietto_emit::ports::CompletionPortImpl;
use pietto_emit::py::StageColumnOrNestedRead;
use pietto_plan::_project::project_sql_plan::{CompiledSQLDefinition, CompiledSQLPort};
use pietto_plan::_project::project_sql_plan::{CompiledSQLPlan, build_compiled_sql_plan};
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, SchemaError, Value as RecordValue, content_pin, decode, encode,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::project_completed_semantics::derive_compiled_semantics;
use pietto_project_core::_project::project_values::ProjectValuesLiteral;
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

fn plan_ref(item: &PlanRef) -> String {
    match item {
        PlanRef::Compiled(r) => format!("{}:{}", r.kind, r.position),
        PlanRef::Project(_) => "project".to_owned(),
    }
}

fn sym(item: Option<&Arc<SQLSymbol>>) -> String {
    item.map_or("-".to_owned(), |s| {
        format!("{}/{}/{}", s.position, plan_ref(&s.binding), s.name)
    })
}

fn title(flag: bool) -> &'static str {
    if flag { "True" } else { "False" }
}

fn realization(item: &Realization) -> String {
    let nullable = match &item.nullable {
        BoolOrStr::Bool(flag) => title(*flag).to_owned(),
        BoolOrStr::Str(text) => text.clone(),
    };
    format!("{}/{nullable}", item.tag)
}

fn py(item: &ProjectValuesLiteral) -> String {
    match item {
        ProjectValuesLiteral::None => "None".to_owned(),
        ProjectValuesLiteral::Bool(flag) => title(*flag).to_owned(),
        ProjectValuesLiteral::Int(value) => format!("int:{}", value.decimal_unlimited()),
        ProjectValuesLiteral::Float(value) => format!("float:{}", value.to_bits()),
        ProjectValuesLiteral::Str(value) => format!("str:{value}"),
    }
}

fn terminal(item: &Terminal) -> String {
    match item {
        Terminal::Compiled(port) => format!("{}:{}", port.r#ref.kind, port.r#ref.position),
        _ => "project".to_owned(),
    }
}

fn values_line(body: &ValuesBody) -> String {
    let OrCompiled::Compiled(subject) = &body.body else {
        panic!("a compiled body")
    };
    let mut out = vec![
        format!(
            "index={} final={} symbol={} scope={}",
            body.index,
            title(body.r#final),
            sym(body.symbol.as_ref()),
            sym(Some(&body.scope))
        ),
        format!(
            "body={}:{} function={} arguments=[{}]",
            subject.r#ref.kind,
            subject.r#ref.position,
            body.function.as_deref().unwrap_or("None"),
            (body.arguments.iter().map(ToString::to_string))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        format!(
            "terminals={}",
            body.terminals
                .iter()
                .map(terminal)
                .collect::<Vec<_>>()
                .join(",")
        ),
        format!(
            "cte={}",
            (body.cte_columns.iter().map(|s| sym(Some(s))))
                .collect::<Vec<_>>()
                .join(",")
        ),
        format!(
            "rows={}",
            (body.rows.iter())
                .map(|row| row.iter().map(py).collect::<Vec<_>>().join(","))
                .collect::<Vec<_>>()
                .join(";")
        ),
    ];
    for c in &body.columns {
        let OrCompiled::Compiled(source) = &c.source else {
            panic!("a compiled source")
        };
        out.push(format!(
            "col {} src={}:{}/{} export={} output={} real={} phys={} sym={} label={} column={}/{}/{}/{}",
            c.ordinal,
            source.r#ref.kind,
            source.r#ref.position,
            source.name,
            plan_ref(&c.export.r#ref()),
            terminal(&c.output),
            realization(&c.realization),
            c.physical,
            sym(Some(&c.symbol)),
            c.label,
            c.column.position,
            c.column.name,
            plan_ref(&c.column.terminal),
            title(Arc::ptr_eq(c.column.realization(), &c.realization)),
        ));
    }
    out.join(" | ")
}

fn cref(item: &CompiledIRReference) -> String {
    format!("{}:{}", item.kind, item.position)
}

fn set_line(body: &SetBody) -> String {
    let subject = body.body.compiled();
    let mut out = vec![
        format!(
            "index={} final={} symbol={} body={} kind={} quantifier={} fold={} requires={}",
            body.index,
            title(body.r#final),
            sym(body.symbol.as_ref()),
            cref(&subject.r#ref),
            body.kind.value(),
            body.quantifier.value(),
            subject.fold,
            title(subject.requires_equivalence())
        ),
        format!(
            "terminals={}",
            body.terminals
                .iter()
                .map(terminal)
                .collect::<Vec<_>>()
                .join(",")
        ),
        format!(
            "cte={}",
            (body.cte_columns.iter().map(|s| sym(Some(s))))
                .collect::<Vec<_>>()
                .join(",")
        ),
    ];
    for o in &body.operands {
        out.push(format!(
            "op {} operand={} use={} source={} sym={} columns={} inputs={}",
            o.position,
            cref(&o.operand.compiled().r#ref),
            cref(&o.r#use.original.compiled().r#ref),
            o.source
                .as_ref()
                .map_or("-".to_owned(), |s| cref(&s.compiled().r#ref)),
            sym(Some(&o.symbol)),
            (o.columns.iter().map(|c| c.name.as_str()))
                .collect::<Vec<_>>()
                .join(","),
            (o.inputs.iter().map(|i| cref(&i.compiled().r#ref)))
                .collect::<Vec<_>>()
                .join(","),
        ));
    }
    for c in &body.columns {
        out.push(format!(
            "col {} src={} export={} output={} inputs={} real={} sym={} label={} column={}/{}/{}/{}",
            c.ordinal,
            cref(&c.source.compiled().r#ref),
            plan_ref(&c.export.r#ref()),
            terminal(&c.output),
            (c.inputs.iter().map(|i| i.name.as_str()))
                .collect::<Vec<_>>()
                .join(","),
            realization(&c.realization),
            sym(Some(&c.symbol)),
            c.label,
            c.column.position,
            c.column.name,
            plan_ref(&c.column.terminal),
            title(Arc::ptr_eq(c.column.realization(), &c.realization)),
        ));
    }
    out.join(" | ")
}

fn join_line(body: &JoinBody) -> String {
    let subject = body.join.compiled();
    let mut out = vec![
        format!(
            "index={} symbol={} body={} kind={} on={} membership={} sentinel={}",
            body.index,
            sym(Some(&body.symbol)),
            cref(&subject.r#ref),
            subject.kind.value(),
            subject.on.as_deref().map_or("-".to_owned(), cref),
            body.membership.unwrap_or("None"),
            body.sentinel.as_ref().map_or("-".to_owned(), plan_ref),
        ),
        format!(
            "cte={}",
            (body.cte_columns.iter().map(|s| sym(Some(s))))
                .collect::<Vec<_>>()
                .join(",")
        ),
    ];
    for i in [&body.inputs.0, &body.inputs.1] {
        out.push(format!(
            "in {} part={} use={} sym={} columns={} ports={} source={}",
            i.ordinal,
            cref(&i.original.compiled().r#ref),
            cref(&i.r#use.as_ref().expect("use").original.compiled().r#ref),
            sym(Some(&i.symbol)),
            (i.columns.iter())
                .map(|c| match c {
                    StageColumnOrNestedRead::StageColumn(c) => c.name.clone(),
                    StageColumnOrNestedRead::NestedRead(_) => "nested".to_owned(),
                })
                .collect::<Vec<_>>()
                .join(","),
            i.ports.iter().map(plan_ref).collect::<Vec<_>>().join(","),
            i.source.as_ref().map_or("-".to_owned(), plan_ref),
        ));
    }
    for e in &body.equalities {
        out.push(format!(
            "eq part={} {}/{} {}/{} {}/{}",
            cref(&e.original.compiled().r#ref),
            e.left.name,
            e.right.name,
            plan_ref(&e.left_port),
            plan_ref(&e.right_port),
            sym(e.left_scope.as_ref()),
            sym(e.right_scope.as_ref()),
        ));
    }
    for c in &body.columns {
        let c = match c {
            JoinOutput::Column(c) => c,
            JoinOutput::Withheld(_) => {
                out.push("col WithheldPort".to_owned());
                continue;
            }
            JoinOutput::Group(_) => {
                out.push("col ResultGroupColumn".to_owned());
                continue;
            }
        };
        out.push(format!(
            "col {} port={} match={} label={} sym={} scope={} read={} column={}/{}/{}/{}/{}",
            c.position,
            cref(&c.port.compiled().r#ref),
            cref(&c.r#match.compiled().r#ref),
            c.label,
            sym(Some(&c.symbol)),
            sym(c.scope.as_ref()),
            c.read.name,
            c.column.position,
            c.column.name,
            plan_ref(&c.column.terminal),
            realization(c.column.realization()),
            sym(c.column.scope.as_ref()),
        ));
    }
    out.join(" | ")
}

fn scope_definition(definition: &Arc<CompiledSQLDefinition>) -> Arc<ScopeDefinition> {
    Arc::new(ScopeDefinition {
        original: OrCompiled::Compiled(definition.clone()),
        terminals: (definition.exports.iter())
            .map(|p| Terminal::Compiled(p.clone()))
            .collect(),
    })
}

/// `use_bindings` as `_emit_compiled` builds it (the dump's `scope_uses`).
fn scope_uses(
    plan: &CompiledSQLPlan,
    definition_of: &dyn Fn(&RecordValue) -> Option<Arc<CompiledSQLDefinition>>,
) -> IndexMap<Address, Arc<ScopeUse>> {
    let mut uses = IndexMap::new();
    let mut position = 0;
    for (address, record) in &plan.ir.completed.root.records {
        if address.kind != "use" {
            continue;
        }
        let (Some(producer), Some(consumer)) = (
            definition_of(record.get("producer").expect("producer")),
            definition_of(record.get("consumer").expect("consumer")),
        ) else {
            continue;
        };
        let RecordValue::Tuple(ports) = record.get("ports").expect("ports") else {
            panic!("ports")
        };
        let owner = plan.references[&**address].clone();
        let bindings = (ports.iter())
            .map(|p| {
                let canonical = plan.ports[p.address().expect("port")].clone();
                let local = Arc::new(CompiledSQLPort {
                    r#ref: Arc::new(CompiledIRReference {
                        scope: Default::default(),
                        kind: "input_port".to_owned(),
                        position,
                    }),
                    owner: owner.clone(),
                    field: canonical.field.clone(),
                    identity: canonical.identity.clone(),
                    producer_port: Some(canonical.r#ref.clone()),
                });
                position += 1;
                Arc::new(TerminalBinding {
                    canonical: OrCompiled::Compiled(canonical.clone()),
                    terminal: Terminal::Compiled(canonical),
                    input_port: OrCompiled::Compiled(local),
                })
            })
            .collect();
        uses.insert(
            (**address).clone(),
            Arc::new(ScopeUse {
                original: OrCompiled::Compiled(Arc::new(CompiledSubject { r#ref: owner })),
                producer: scope_definition(&producer),
                consumer: scope_definition(&consumer),
                bindings,
            }),
        );
    }
    uses
}

/// A stand-in producer: the builder only stores it.
fn dummy_producer(plan: &CompiledSQLPlan) -> Producer {
    let definition = scope_definition(&plan.definitions[0]);
    let reference = plan.definitions[0].r#ref.clone();
    Producer::Unit(Unit::Values(Arc::new(ValuesBody {
        definition,
        body: OrCompiled::Compiled(Arc::new(CompiledValuesSubject {
            r#ref: reference.clone(),
        })),
        index: 0,
        columns: Vec::new(),
        rows: Vec::new(),
        terminals: Vec::new(),
        r#final: false,
        symbol: None,
        cte_columns: Vec::new(),
        scope: SQLSymbol::new(0, reference, "dummy"),
        predicate: (),
        aggregation: (),
        window: (),
        function: None,
        arguments: Vec::new(),
    })))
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

/// One cell's lines, as the dump renders them.
fn lines(raw: &str) -> Vec<String> {
    let plan = plan_of(raw);
    let records = &plan.ir.completed.root.records;
    let family = match records[&Address::new("target", 0)].get("family") {
        Ok(RecordValue::Str(family)) => family.clone(),
        _ => panic!("a target family"),
    };
    let definition_of = |value: &RecordValue| {
        let reference = plan.references.get(value.address()?)?;
        (plan.definitions.iter())
            .find(|d| Arc::ptr_eq(&d.r#ref, reference))
            .cloned()
    };
    let uses = scope_uses(&plan, &definition_of);
    let facts: IndexMap<_, _> = (plan.ir.completed.facts.iter())
        .map(|f| (&*f.address, f))
        .collect();
    let mut out = Vec::new();
    for (address, record) in records {
        if address.kind == "set" {
            let at = format!("set:{}", address.position);
            let Some(definition) = definition_of(&RecordValue::Address((**address).clone())) else {
                out.push(format!("{at} nodef"));
                continue;
            };
            let RecordValue::Tuple(outputs) = record.get("outputs").expect("outputs") else {
                panic!("outputs")
            };
            let definition = Arc::new(ScopeDefinition {
                original: OrCompiled::Compiled(definition),
                terminals: (outputs.iter())
                    .map(|p| Terminal::Compiled(plan.ports[p.address().expect("port")].clone()))
                    .collect(),
            });
            let RecordValue::Tuple(operands) = record.get("operands").expect("operands") else {
                panic!("operands")
            };
            let producers: Vec<setting::CompiledSetProducer> = (operands.iter())
                .map(|use_address| {
                    let use_address = use_address.address().expect("use");
                    let use_record = &records[use_address];
                    let produced = use_record.get("producer").expect("producer");
                    let reference = &plan.references[produced.address().expect("producer")];
                    let RecordValue::Tuple(ports) = use_record.get("ports").expect("ports") else {
                        panic!("ports")
                    };
                    let reads = (ports.iter().enumerate())
                        .map(|(i, p)| {
                            let p = p.address().expect("port");
                            let mut column = StageColumn::new(
                                i as i64,
                                &format!("r{i}"),
                                plan.ports[p].r#ref.clone().into(),
                                facts[p].realization.clone().expect("a realization"),
                            );
                            column.realization = facts[p].realization.clone();
                            Arc::new(column)
                        })
                        .collect();
                    (
                        dummy_producer(&plan),
                        (plan.sources.iter())
                            .find(|s| Arc::ptr_eq(&s.r#ref, reference))
                            .cloned(),
                        reads,
                        uses[use_address].clone(),
                    )
                })
                .collect();
            match setting::build_compiled_unit(&plan, record, &definition, &producers) {
                Ok(body) => out.push(format!("{at} {}", set_line(&body))),
                Err(error) => out.push(format!("{at} raise {}", failure(&error))),
            }
            continue;
        }
        if address.kind == "join" {
            let at = format!("join:{}", address.position);
            let RecordValue::Tuple(layout) = record.get("layout").expect("layout") else {
                panic!("layout")
            };
            let RecordValue::Tuple(aliases) = &layout[2] else {
                panic!("aliases")
            };
            let RecordValue::Tuple(inputs) = record.get("inputs").expect("inputs") else {
                panic!("inputs")
            };
            let images: Vec<joining::CompiledJoinImage> = (inputs.iter().enumerate())
                .map(|(ordinal, use_address)| {
                    let use_address = use_address.address().expect("use");
                    let use_record = &records[use_address];
                    let produced = use_record.get("producer").expect("producer");
                    let reference = &plan.references[produced.address().expect("producer")];
                    let RecordValue::Str(alias) = &aliases[ordinal] else {
                        panic!("alias")
                    };
                    let symbol = SQLSymbol::new(
                        ordinal as i64,
                        plan.references[use_address].clone(),
                        alias.clone(),
                    );
                    let RecordValue::Tuple(ports) = use_record.get("ports").expect("ports") else {
                        panic!("ports")
                    };
                    let columns = (ports.iter().enumerate())
                        .map(|(i, p)| {
                            let p = p.address().expect("port");
                            let mut column = StageColumn::new(
                                i as i64,
                                &format!("r{i}"),
                                plan.ports[p].r#ref.clone().into(),
                                facts[p].realization.clone().expect("a realization"),
                            );
                            column.realization = facts[p].realization.clone();
                            column.scope = Some(symbol.clone());
                            StageColumnOrNestedRead::StageColumn(Arc::new(column))
                        })
                        .collect();
                    (
                        dummy_producer(&plan),
                        (plan.sources.iter())
                            .find(|s| Arc::ptr_eq(&s.r#ref, reference))
                            .map(|s| s.r#ref.clone()),
                        symbol,
                        columns,
                        uses[use_address].clone(),
                    )
                })
                .collect();
            match joining::build_compiled_unit(&plan, record, &images, None) {
                Ok(body) => out.push(format!("{at} {}", join_line(&body))),
                Err(error) => out.push(format!("{at} raise {}", failure(&error))),
            }
            continue;
        }
        if !matches!(address.kind.as_str(), "values" | "table_function") {
            continue;
        }
        let at = format!("{}:{}", address.kind, address.position);
        let definition = plan.references.get(&**address).and_then(|reference| {
            (plan.definitions.iter()).find(|d| Arc::ptr_eq(&d.r#ref, reference))
        });
        let Some(definition) = definition else {
            out.push(format!("{at} nodef"));
            continue;
        };
        let RecordValue::Tuple(outputs) = record.get("outputs").expect("outputs") else {
            panic!("outputs")
        };
        let definition = Arc::new(ScopeDefinition {
            original: OrCompiled::Compiled(definition.clone()),
            terminals: (outputs.iter())
                .map(|p| Terminal::Compiled(plan.ports[p.address().expect("port")].clone()))
                .collect(),
        });
        match build_compiled_unit(&plan, record, &definition, &family) {
            Ok(body) => out.push(format!("{at} {}", values_line(&body))),
            Err(error) => out.push(format!("{at} raise {}", failure(&error))),
        }
    }
    out
}

#[test]
fn compiled_units_match_the_oracle() {
    let fixture = include_str!("fixtures/compiled_units.jsonl");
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
