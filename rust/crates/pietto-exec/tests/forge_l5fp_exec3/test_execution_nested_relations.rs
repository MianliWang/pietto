//! `tests/test_execution_nested_relations.py` (base `c32efdd`): the compiled form of a Collect
//! read and the reserved Unnest. Real compiled builds of the test's own programs (recorded as
//! `build_case` inputs in `fixtures/forge_l5fp_exec3.json`: `nested/*`, `unnest/*`, `opened/*`,
//! `s16/*`, `real/*`, `listop/*`) are changed record by record.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_lowering::{Emitted, emit_compiled};
use pietto_compiled::_project::project_compiled_verification::{RELATIONS, verify_description};
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::ArtifactFields;
use pietto_plan::_project::project_sql_plan_verification::verify_compiled_sql_plan;
use pietto_project_base::_project::project_compiled_schema::{
    Address, COLLECT_OPERATOR, Description, Record, Records, SchemaError, Value, collection_source,
    fields_of, selected_relations,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_results::_project::project_result_contract::{
    PiettoResultContract, Shape, build_result_contract,
};

use super::common::{Dumped, built_from, dumped};
use crate::forge::{artifact, rooted, supported};

fn s(text: &str) -> Value {
    Value::str(text)
}

fn pair(a: &str, b: &str) -> Value {
    Value::Tuple(vec![s(a), s(b)])
}

fn collection() -> Value {
    pair("collection", "non_null")
}

fn addr(address: &Address) -> Value {
    Value::Address(address.clone())
}

fn at(value: &Value) -> &Address {
    value
        .address()
        .unwrap_or_else(|| panic!("not an address: {value:?}"))
}

fn items(value: &Value) -> &[Value] {
    value
        .tuple()
        .unwrap_or_else(|| panic!("not a tuple: {value:?}"))
}

fn get<'a>(record: &'a Record, name: &str) -> &'a Value {
    record.get(name).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// `_records(description)`.
fn records(description: &Description) -> Records {
    description.by_address()
}

/// `_set(record, **fields)`.
fn set(record: &Record, fields: &[(&str, Value)]) -> Record {
    let names = fields_of(&record.address.kind).expect("a kind");
    let mut values = record.values.clone();
    for (name, value) in fields {
        let i = names.iter().position(|n| n == name).expect("a field");
        values[i] = value.clone();
    }
    Record {
        address: record.address.clone(),
        values,
    }
}

/// `_changed(description, *records)`: each address's last record wins (a dict).
fn changed(description: &Description, changes: &[Record]) -> Description {
    let new: HashMap<&Address, &Record> = changes.iter().map(|r| (&r.address, r)).collect();
    let mut result = description.clone();
    for (_, group) in &mut result.members {
        for record in group.iter_mut() {
            if let Some(found) = new.get(&record.address) {
                *record = Arc::new((*found).clone());
            }
        }
    }
    result
}

/// `_one(records, kind, **fields)`.
fn one<'a>(records: &'a Records, kind: &str, fields: &[(&str, Value)]) -> &'a Record {
    let found: Vec<&Record> = (records.values().map(Arc::as_ref))
        .filter(|r| r.address.kind == kind && fields.iter().all(|(n, v)| get(r, n) == v))
        .collect();
    assert_eq!(found.len(), 1, "one {kind} {fields:?}");
    found[0]
}

fn of_kind<'a>(records: &'a Records, kind: &'a str) -> impl Iterator<Item = &'a Record> + 'a {
    (records.values().map(Arc::as_ref)).filter(move |r| r.address.kind == kind)
}

/// `_collected(description)`: each scalar read of a let's parent projection row read as a
/// Collect, with the ports and any output that carry its value.
fn collected(description: &Description) -> Description {
    let records = records(description);
    let mut changes = Vec::new();
    for block in of_kind(&records, "expression_block_use") {
        let operation = &records[at(get(block, "operation"))];
        assert_eq!(get(operation, "operator"), &pair("scalar", "scalar"));
        let port = one(&records, "port", &[("source", addr(&operation.address))]);
        let mut carried: HashSet<Address> = HashSet::from([port.address.clone()]);
        for read in of_kind(&records, "read") {
            if get(read, "port") == &addr(&port.address) {
                carried.insert(
                    one(&records, "port", &[("source", addr(&read.address))])
                        .address
                        .clone(),
                );
            }
        }
        changes.push(set(block, &[("column", Value::None)]));
        changes.push(set(
            operation,
            &[
                ("operator", pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)),
                ("logical", collection()),
            ],
        ));
        for address in &carried {
            changes.push(set(&records[address], &[("logical", collection())]));
        }
        for output in of_kind(&records, "output") {
            if get(output, "port")
                .address()
                .is_some_and(|a| carried.contains(a))
            {
                changes.push(set(output, &[("logical", collection())]));
            }
        }
    }
    changed(description, &changes)
}

fn category(error: &SchemaError) -> String {
    match error {
        SchemaError::Compiled(error) => error.0.clone(),
        SchemaError::Python(class) | SchemaError::Raised(class, _) => {
            panic!("{class}, not a CompiledError")
        }
    }
}

/// `_refused(description)`.
fn refused(description: &Description) -> String {
    match verify_description(description, &ExecArtifactPortImpl) {
        Ok(()) => panic!("verified"),
        Err(error) => category(&error),
    }
}

fn verified(description: &Description) {
    if let Err(error) = verify_description(description, &ExecArtifactPortImpl) {
        panic!("refused: {error:?}");
    }
}

fn check() -> Arc<DescriptionCheckImpl<ExecArtifactPortImpl>> {
    Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl))
}

fn lower(root: &Arc<CompiledProjectInput>) -> Result<Emitted, SchemaError> {
    emit_compiled(root, &[], None, &ExecArtifactPortImpl)
}

/// One recorded program: its project directory, live outcome and compiled build.
struct Built {
    directory: PathBuf,
    outcome: Arc<EmissionOutcome>,
    build: Arc<CompiledProjectInput>,
}

impl Built {
    fn description(&self) -> &Description {
        &self.build.description
    }

    fn sql(&self) -> &[u8] {
        &(self.outcome.artifact.as_ref().expect("an artifact"))
            .base()
            .expect("a base")
            .rendered
            .sql
    }

    /// `_contract_of(artifact)` of the live artifact.
    fn contract(&self) -> Arc<PiettoResultContract> {
        let a = (self.outcome.artifact.as_ref().expect("an artifact"))
            .base()
            .expect("a base");
        build_result_contract(
            &a.arena,
            &Verification::ProjectSQLPlanVerification(a.request.verification.clone()),
            a.request.scalar_meaning.as_ref(),
        )
        .unwrap_or_else(|_| panic!("live contract"))
    }
}

/// `build_compiled(artifact)` of a recorded program.
fn compiled(key: &str) -> Built {
    compiled_from(key, dumped(key))
}

/// [`compiled`] of `item`, the case `key` as a test has edited it.
fn compiled_from(key: &str, item: Dumped) -> Built {
    let (directory, outcome) = built_from(key, item);
    let live = artifact(&outcome);
    let ArtifactFields::Project(base) = live.fields() else {
        panic!("a live artifact")
    };
    let build = build_compiled(
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
        supported(),
        check(),
    )
    .unwrap_or_else(|e| panic!("{key}: build_compiled: {e:?}"));
    Built {
        directory,
        outcome,
        build,
    }
}

/// `_contract_of(lowered)`.
fn lowered_contract(lowered: &Emitted) -> Arc<PiettoResultContract> {
    let a = &lowered.0;
    build_result_contract(
        &pietto_ast::ast_nodes::Ast::default(),
        &Verification::CompiledSQLPlanVerification(a.request.verification.clone()),
        a.request.scalar_meaning.as_ref(),
    )
    .unwrap_or_else(|_| panic!("lowered contract"))
}

/// `_shape(contract)`.
fn shape(contract: &PiettoResultContract) -> Vec<String> {
    fn leaf(field: &pietto_results::_project::project_result_contract::ResultField) -> String {
        let canonical = field.canonical().map(|c| c.name.clone());
        let meaning = field.meaning.as_ref().map(|m| match m {
            pietto_emit::_project::project_scalar_meaning::Meaning::Clock => "clock".to_owned(),
            pietto_emit::_project::project_scalar_meaning::Meaning::Converted => {
                "converted".to_owned()
            }
            pietto_emit::_project::project_scalar_meaning::Meaning::UuidParameter(n) => {
                format!("uuid_parameter:{n}")
            }
            _ => format!("{:?}", m.law()),
        });
        format!(
            "{}|{}|{canonical:?}|{:?}|{meaning:?}",
            field.ordinal, field.label, field.nullability
        )
    }
    (contract.shape.fields.iter())
        .map(|f| match &f.shape {
            Shape::Nested(nested) => format!(
                "{}|{}|{:?}|{:?}",
                f.ordinal,
                f.label,
                f.nullability,
                nested.fields.iter().map(|c| leaf(c)).collect::<Vec<_>>()
            ),
            Shape::Scalar(_) => leaf(f),
        })
        .collect()
}

fn nested_in(contract: &PiettoResultContract) -> bool {
    (contract.shape.fields.iter()).any(|f| matches!(f.shape, Shape::Nested(_)))
}

/// `_unnest(records, position)`.
fn unnest(records: &Records, position: i64) -> Record {
    let owner = one(records, "declaration", &[("label", s("result"))]);
    let source = one(
        records,
        "port",
        &[
            ("owner", addr(&Address::new("source", 0))),
            ("ordinal", Value::Int(0)),
        ],
    );
    Record {
        address: Address::new("unnest", position),
        values: vec![
            addr(&owner.address),
            Value::Int(0),
            addr(&source.address),
            Value::Tuple(vec![]),
            Value::Tuple(vec![]),
            Value::Tuple(vec![
                Value::None,
                Value::Tuple(vec![]),
                s("u0"),
                Value::Bool(false),
                Value::None,
            ]),
        ],
    }
}

/// `_with(description, member, records, first=)`.
fn with(description: &Description, member: &str, added: &[Record], first: bool) -> Description {
    let mut result = description.clone();
    for (name, group) in &mut result.members {
        if name == member {
            let at = if first { 0 } else { group.len() };
            group.splice(at..at, added.iter().cloned().map(Arc::new));
        }
    }
    result
}

/// tests/test_execution_nested_relations.py::test_an_unbound_unnest_record_decodes_and_is_refused
///
/// No bundle holds a record any more, so the forged description is refused as a root.
#[test]
fn test_an_unbound_unnest_record_decodes_and_is_refused() {
    let built = compiled("nested/postgres");
    let description = built.description();
    let records = records(description);
    assert_eq!(
        fields_of("unnest"),
        Some(&["owner", "position", "source", "fields", "outputs", "layout"][..])
    );
    assert!(!RELATIONS.contains(&"unnest"));
    for (member, first) in [
        ("structure", true),
        ("structure", false),
        ("outputs", false),
    ] {
        for count in [1, 2] {
            let added: Vec<Record> = (0..count).map(|i| unnest(&records, i)).collect();
            let forged = with(description, member, &added, first);
            let reserved = self::records(&forged);
            let relations = selected_relations(&reserved, &reserved[&forged.query]).expect("ok");
            assert!(
                !relations
                    .iter()
                    .any(|v| v.address().is_some_and(|a| a.kind == "unnest"))
            );
            let category = if member == "outputs" {
                "COMPILED_RECORD_ORDER"
            } else {
                "COMPILED_UNNEST"
            };
            let refusal = refused(&forged);
            assert!(refusal.starts_with(category), "{member} {count}: {refusal}");
            let Err(error) = rooted(forged) else {
                panic!("loaded")
            };
            assert!(self::category(&error).starts_with(category));
        }
    }
}

/// tests/test_execution_nested_relations.py::test_the_described_collects_verify_as_structure
#[test]
fn test_the_described_collects_verify_as_structure() {
    for name in ["postgres", "join", "parent"] {
        let description = collected(compiled(&format!("nested/{name}")).description());
        verified(&description);
        let records = records(&description);
        let collects = (of_kind(&records, "operation"))
            .filter(|r| get(r, "operator") == &pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1))
            .count();
        assert_eq!(collects, if name == "postgres" { 2 } else { 1 });
        // The hidden ORDER key of each collected let stays a helper port of its projection row.
        for block in of_kind(&records, "expression_block_use") {
            let result = &records[at(get(block, "producer"))];
            let key = &items(&items(get(result, "ordering"))[0])[0];
            let hidden = get(&records[at(key)], "port");
            assert!(
                !items(get(result, "projection"))
                    .iter()
                    .any(|p| get(&records[at(p)], "port") == hidden)
            );
        }
    }
}

/// `_postgres(built)`.
fn postgres() -> (Description, Records, Record, Record, Record) {
    let description = collected(compiled("nested/postgres").description());
    let records = records(&description);
    let mut blocks: Vec<&Record> = of_kind(&records, "expression_block_use").collect();
    blocks.sort_by_key(|r| r.address.position);
    let [closed, captured] = blocks[..] else {
        panic!("two blocks")
    };
    let layout = |r: &Record| items(get(&records[at(get(r, "producer"))], "layout")).to_vec();
    assert!(!layout(closed).last().expect("a layout").is_none());
    assert!(layout(captured).last().expect("a layout").is_none());
    let owner = get(&records[at(get(closed, "consumer"))], "owner").clone();
    let r#where = one(&records, "row", &[("stage", s("where")), ("owner", owner)]).clone();
    let (closed, captured) = (closed.clone(), captured.clone());
    (description, records, closed, captured, r#where)
}

/// tests/test_execution_nested_relations.py::test_a_collect_reads_one_ordered_let_result_into_the_entry_projection
#[test]
fn test_a_collect_reads_one_ordered_let_result_into_the_entry_projection() {
    let (description, records, closed, captured, r#where) = postgres();
    let collect = &records[at(get(&closed, "operation"))];
    let producer = &records[at(get(&closed, "producer"))];
    let projection = &records[at(get(producer, "input"))];
    let cases = [
        ("column", set(&closed, &[("column", Value::Int(0))])),
        (
            "producer_projection",
            set(&closed, &[("producer", addr(&projection.address))]),
        ),
        (
            "unordered_producer",
            set(producer, &[("ordering", Value::Tuple(vec![]))]),
        ),
        (
            "consumer_of_a_let",
            set(&closed, &[("consumer", addr(&projection.address))]),
        ),
        // Two Collects of one captured let: its inline unit renders once.
        (
            "inline_read_twice",
            set(&closed, &[("producer", get(&captured, "producer").clone())]),
        ),
    ];
    for (name, change) in cases {
        assert_eq!(
            refused(&changed(&description, &[change])),
            "COMPILED_EXPRESSION_BLOCK_USE",
            "{name}"
        );
    }
    // One Collect has exactly one block use and no operand.
    assert_eq!(
        refused(&changed(
            &description,
            &[set(&captured, &[("operation", addr(&collect.address))])]
        )),
        "COMPILED_EXPRESSION_BLOCK_USE_INVENTORY"
    );
    let operand = items(get(&r#where, "values"))[0].clone();
    assert_eq!(
        refused(&changed(
            &description,
            &[set(collect, &[("operands", Value::Tuple(vec![operand]))])]
        )),
        "COMPILED_OPERATOR_ARITY"
    );
    // Nowhere else than one direct value of its parent's projection row.
    let comparison = &records[at(get(&r#where, "predicate"))];
    let right = items(get(comparison, "operands"))[1].clone();
    for change in [
        set(&r#where, &[("predicate", addr(&collect.address))]),
        set(
            comparison,
            &[(
                "operands",
                Value::Tuple(vec![addr(&collect.address), right.clone()]),
            )],
        ),
    ] {
        assert_eq!(
            refused(&changed(&description, &[change])),
            "COMPILED_COLLECT_PLACEMENT"
        );
    }
    let joined = collected(compiled("nested/join").description());
    let join_records = self::records(&joined);
    let block = one(&join_records, "expression_block_use", &[]);
    let join = one(&join_records, "join", &[]);
    let value = &join_records[&Address::new("join_value", 0)];
    assert_eq!(
        refused(&changed(
            &joined,
            &[set(join, &[("predicate", get(block, "operation").clone())])]
        )),
        "COMPILED_COLLECT_PLACEMENT"
    );
    // A JOIN value admits no operation at all.
    assert_eq!(
        refused(&changed(
            &joined,
            &[set(value, &[("input", get(block, "operation").clone())])]
        )),
        "COMPILED_REFERENCE"
    );
}

/// tests/test_execution_nested_relations.py::test_a_collect_stands_in_its_lets_parent_entry_or_not
#[test]
fn test_a_collect_stands_in_its_lets_parent_entry_or_not() {
    let description = collected(compiled("nested/parent").description());
    let records = records(&description);
    let entry = &records[at(get(&records[&description.query], "declaration"))];
    let block = one(&records, "expression_block_use", &[]);
    let parent = &records[at(get(&records[at(get(block, "consumer"))], "owner"))];
    let port = one(
        &records,
        "port",
        &[("source", get(block, "operation").clone())],
    );
    // The entry's `from` input names the parent's collection port.
    let reader = one(&records, "use", &[("producer", get(port, "owner").clone())]);
    assert_ne!(parent.address, entry.address);
    assert_eq!(
        get(&records[at(get(reader, "consumer"))], "owner"),
        &addr(&entry.address)
    );
    assert!(items(get(reader, "ports")).contains(&addr(&port.address)));
    verified(&description);
    // A let of another table or query: the Collect stands outside its parent.
    let r#let = &records[at(get(&records[at(get(block, "producer"))], "owner"))];
    let moved = set(
        r#let,
        &["module", "module_position", "position"].map(|n| (n, get(entry, n).clone())),
    );
    assert_eq!(
        refused(&changed(&description, &[moved])),
        "COMPILED_EXPRESSION_BLOCK_USE"
    );
    // A named reader may select the exact collection again (S16).
    let scalars: Vec<&Record> = (of_kind(&records, "read"))
        .filter(|r| get(r, "use") == &addr(&reader.address))
        .collect();
    let [scalar] = scalars[..] else {
        panic!("one read")
    };
    let selected = one(&records, "port", &[("source", addr(&scalar.address))]);
    let again = [
        set(scalar, &[("port", addr(&port.address))]),
        set(selected, &[("logical", collection())]),
        set(
            one(&records, "output", &[("port", addr(&selected.address))]),
            &[("logical", collection())],
        ),
    ];
    let again = changed(&description, &again);
    verified(&crate::recorded_reliances::relied(again));
}

/// tests/test_execution_nested_relations.py::test_a_table_function_beside_the_lets_is_no_parent
#[test]
fn test_a_table_function_beside_the_lets_is_no_parent() {
    let description = collected(compiled("nested/series").description());
    verified(&description);
    let records = records(&description);
    let rows: HashSet<&Value> = (of_kind(&records, "expression_block_use"))
        .map(|r| get(r, "consumer"))
        .collect();
    assert_eq!(rows.len(), 1);
    let row = &records[at(rows.into_iter().next().expect("a row"))];
    let function = get(one(&records, "table_function", &[]), "owner").clone();
    let moved = set(row, &[("owner", function)]);
    assert_eq!(
        refused(&changed(&description, &[moved])),
        "COMPILED_EXPRESSION_BLOCK_USE"
    );
}

/// tests/test_execution_nested_relations.py::test_only_a_collect_and_its_carriers_have_a_collection_logical
#[test]
fn test_only_a_collect_and_its_carriers_have_a_collection_logical() {
    let (description, records, closed, _, r#where) = postgres();
    let collect = &records[at(get(&closed, "operation"))];
    let port = one(&records, "port", &[("source", addr(&collect.address))]);
    let read = one(&records, "read", &[("port", addr(&port.address))]);
    let carried = one(&records, "port", &[("source", addr(&read.address))]);
    let output = one(&records, "output", &[("port", addr(&carried.address))]);
    let scanned = one(
        &records,
        "port",
        &[
            ("owner", addr(&Address::new("source", 0))),
            ("ordinal", Value::Int(0)),
        ],
    );
    let owner_values = get(&records[at(get(port, "owner"))], "values");
    let selected = one(
        &records,
        "port",
        &[("source", items(owner_values)[0].clone())],
    );
    let predicate = &records[at(get(&r#where, "predicate"))];
    let site = addr(&one(&records, "site", &[("role", s("where"))]).address);
    let carrier = &records[at(get(carried, "owner"))];
    let cases: Vec<(&str, Vec<Record>)> = vec![
        (
            "COMPILED_COLLECT_LOGICAL",
            vec![
                set(collect, &[("logical", pair("collection", "nullable"))]),
                set(collect, &[("logical", pair("Int", "nullable"))]),
                set(predicate, &[("logical", collection())]),
            ],
        ),
        (
            "COMPILED_FIELD_LOGICAL",
            vec![set(
                &records[at(get(scanned, "source"))],
                &[("logical", collection())],
            )],
        ),
        (
            "COMPILED_COLLECTION_PORT",
            vec![
                set(scanned, &[("logical", collection())]),
                set(selected, &[("logical", collection())]),
                set(port, &[("logical", pair("collection", "nullable"))]),
                set(port, &[("logical", pair("Int", "nullable"))]),
            ],
        ),
        // A collection is never an ORDER key nor part of its parent's DISTINCT.
        (
            "COMPILED_COLLECTION_READ",
            vec![
                set(
                    carrier,
                    &[(
                        "ordering",
                        Value::Tuple(vec![Value::Tuple(vec![
                            addr(&read.address),
                            s("asc"),
                            s("last"),
                        ])]),
                    )],
                ),
                set(carrier, &[("distinct", Value::Bool(true))]),
            ],
        ),
        (
            "COMPILED_OUTPUT_PORT",
            vec![
                set(output, &[("logical", pair("Int", "nullable"))]),
                set(output, &[("meaning", s("UUID"))]),
            ],
        ),
        // An operation names no site, a Collect or a flat value alike.
        (
            "COMPILED_OPERATION_SITE",
            vec![
                set(collect, &[("site", site.clone())]),
                set(predicate, &[("site", site.clone())]),
            ],
        ),
    ];
    for (category, changes) in cases {
        for change in changes {
            assert_eq!(
                refused(&changed(&description, std::slice::from_ref(&change))),
                category,
                "{change:?}"
            );
        }
    }
    // A scalar JOIN input cannot acquire a collection logical.
    let flat = compiled("nested/join").build.description.clone();
    for joined in [(*flat).clone(), collected(&flat)] {
        let value = self::records(&joined)[&Address::new("join_value", 0)].clone();
        assert_eq!(
            refused(&changed(
                &joined,
                &[set(&value, &[("logical", collection())])]
            )),
            "COMPILED_COLLECTION_LOGICAL"
        );
    }
}

/// Each stage of a query over a relation with a collected list, which it reads or not, hands the list
/// on as it is: a window too, though no window reads one.
#[test]
fn a_window_hands_on_a_collected_list_and_reads_none() {
    let over = |body: &str| {
        let mut item = dumped("real/closed");
        for (_, text) in &mut item.files {
            *text = text.replace("query result:", "query lists:");
            text.push_str(&format!("query result:\n    from lists\n{body}"));
        }
        compiled_from("real/closed", item)
    };
    for body in [
        "    select id\n    qualify row_number() window(order by id) <= 2\n",
        "    group by nested\n    select nested, n = count()\n    having n > 1\n",
        "    select id, place = row_number() window(partition by id order by id)\n",
    ] {
        let built = over(body);
        verified(built.description());
        without_sources(&built);
        let lowered = lower(&built.build).unwrap_or_else(|e| panic!("{body}: {e:?}"));
        assert_eq!(lowered.0.rendered.sql, built.sql(), "{body}");
    }
    let built = over("    select id, last = max(id) window(partition by id order by id)\n");
    let (description, records) = (built.description(), records(built.description()));
    let window = one(&records, "window", &[]);
    let handed: Vec<_> = (of_kind(&records, "port"))
        .filter(|port| {
            get(port, "owner") == &addr(&window.address) && get(port, "logical") == &collection()
        })
        .collect();
    let [port] = handed[..] else {
        panic!("one list")
    };
    let read = get(port, "source");
    let input = &records[at(get(&records[at(read)], "port"))];
    let value = one(&records, "window_value", &[]);
    let spec = one(&records, "window_spec", &[]);
    let with = |values: &Value, more: Value| {
        Value::Tuple(items(values).iter().cloned().chain([more]).collect())
    };
    let ordering = Value::Tuple(vec![read.clone(), s("asc"), s("last")]);
    let changes = [
        // A key of the window reads the list.
        (
            set(
                spec,
                &[("partition", with(get(spec, "partition"), read.clone()))],
            ),
            "COMPILED_COLLECTION_READ",
        ),
        (
            set(spec, &[("ordering", with(get(spec, "ordering"), ordering))]),
            "COMPILED_COLLECTION_READ",
        ),
        (
            set(
                value,
                &[(
                    "arguments",
                    Value::Tuple(vec![Value::Tuple(vec![s("value"), read.clone()])]),
                )],
            ),
            "COMPILED_COLLECTION_READ",
        ),
        // The window value has the list as an input, but its window another one.
        (
            set(
                window,
                &[(
                    "input",
                    get(&records[at(get(input, "owner"))], "input").clone(),
                )],
            ),
            "COMPILED_WINDOW_INPUT",
        ),
        (
            set(port, &[("logical", pair("collection", "nullable"))]),
            "COMPILED_COLLECTION_PORT",
        ),
        (
            set(port, &[("logical", pair("Int", "non_null"))]),
            "COMPILED_COLLECTION_PORT",
        ),
    ];
    let found = (changes.iter())
        .map(|(change, _)| refused(&changed(description, std::slice::from_ref(change))));
    let expected = changes.iter().map(|(_, category)| *category);
    assert_eq!(found.collect::<Vec<_>>(), expected.collect::<Vec<_>>());
}

/// tests/test_execution_nested_relations.py::test_a_mysql_description_has_no_collect
#[test]
fn test_a_mysql_description_has_no_collect() {
    let description = collected(compiled("nested/mysql").description());
    assert_eq!(refused(&description), "COMPILED_COLLECT_TARGET");
}

/// `_unnest_damage(description, change)`.
fn unnest_damage(description: &Description, change: &str) -> Description {
    let records = records(description);
    let unnest = one(&records, "unnest", &[]);
    let [owner, _position, source, fields, outputs, layout] = &unnest.values[..] else {
        panic!("six values")
    };
    let (fields, outputs, layout) = (items(fields), items(outputs), items(layout));
    let join = &records[at(&layout[2])];
    let inputs = items(get(join, "inputs"));
    let (left, right) = (&records[at(&inputs[0])], &records[at(&inputs[1])]);
    let reversed = |v: &[Value]| Value::Tuple(v.iter().rev().cloned().collect());
    let one_change = |fields: &[(&str, Value)]| changed(description, &[set(unnest, fields)]);
    match change {
        "owner" => {
            let foreign = (of_kind(&records, "declaration"))
                .find(|r| addr(&r.address) != *owner)
                .expect("another declaration");
            one_change(&[("owner", addr(&foreign.address))])
        }
        "source" => {
            let foreign = (items(get(left, "ports")).iter())
                .find(|p| *p != source)
                .expect("another port");
            one_change(&[("source", foreign.clone())])
        }
        "fields" => one_change(&[("fields", reversed(fields))]),
        "logical" => changed(
            description,
            &[set(
                &records[at(&fields[0])],
                &[("logical", pair("Float", "non_null"))],
            )],
        ),
        "outputs" => one_change(&[("outputs", reversed(outputs))]),
        "layout" => {
            let mut wrong = layout[..3].to_vec();
            wrong.extend([Value::Int(0), Value::None]);
            one_change(&[("layout", Value::Tuple(wrong))])
        }
        "wrong_left" => changed(
            description,
            &[set(
                join,
                &[(
                    "inputs",
                    Value::Tuple(vec![addr(&right.address), addr(&left.address)]),
                )],
            )],
        ),
        "wrong_join" => {
            let mut wrong = vec![layout[0].clone(), layout[1].clone(), addr(&left.address)];
            wrong.extend_from_slice(&layout[3..]);
            one_change(&[("layout", Value::Tuple(wrong))])
        }
        "coordinated_children" => {
            let pairs: Vec<(&Value, &Value)> = fields.iter().zip(outputs).rev().collect();
            let new_fields = Value::Tuple(pairs.iter().map(|(f, _)| (*f).clone()).collect());
            let new_outputs = Value::Tuple(pairs.iter().map(|(_, o)| (*o).clone()).collect());
            let mut changes = vec![
                set(
                    unnest,
                    &[("fields", new_fields), ("outputs", new_outputs.clone())],
                ),
                set(right, &[("ports", new_outputs)]),
            ];
            for (ordinal, (field, output)) in pairs.iter().enumerate() {
                changes.push(set(
                    &records[at(output)],
                    &[
                        ("ordinal", Value::Int(ordinal as i64)),
                        ("source", (*field).clone()),
                    ],
                ));
            }
            changed(description, &changes)
        }
        other => panic!("{other}"),
    }
}

/// tests/test_execution_nested_relations.py::test_damaged_literal_unnest_bundle_is_refused_before_lowering
#[test]
fn test_damaged_literal_unnest_bundle_is_refused_before_lowering() {
    let built = compiled("unnest/U1_cross");
    for change in [
        "owner",
        "source",
        "fields",
        "logical",
        "outputs",
        "layout",
        "wrong_left",
        "wrong_join",
        "coordinated_children",
    ] {
        match rooted(unnest_damage(built.description(), change)) {
            Err(SchemaError::Compiled(_)) => {}
            other => panic!("{change}: {:?}", other.map(|_| ())),
        }
    }
}

/// tests/test_execution_nested_relations.py::test_s16_compiled_foreign_or_missing_unnest_anchor_is_refused
#[test]
fn test_s16_compiled_foreign_or_missing_unnest_anchor_is_refused() {
    let built = compiled("s16/sibling");
    for change in ["source", "wrong_left"] {
        match rooted(unnest_damage(built.description(), change)) {
            Err(SchemaError::Compiled(_)) => {}
            other => panic!("{change}: {:?}", other.map(|_| ())),
        }
    }
}

/// tests/test_execution_nested_relations.py::test_opened_unnest_leaves_build_load_lower_and_reject_tampering
#[test]
fn test_opened_unnest_leaves_build_load_lower_and_reject_tampering() {
    for leaves in ["Int-Float-Decimal", "Int-Date-Timestamp-UUID"] {
        let built = compiled(&format!("opened/{leaves}"));
        let lowered = lower(&built.build).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(lowered.0.rendered.sql, built.sql());
        assert_eq!(shape(&lowered_contract(&lowered)), shape(&built.contract()));
        let records = records(built.description());
        let unnest = one(&records, "unnest", &[]);
        let fields: Vec<&Record> = (items(get(unnest, "fields")).iter())
            .map(|a| &*records[at(a)])
            .collect();
        let head = |f: &Record| items(get(f, "logical"))[0].clone();
        let damages: Vec<Record> = if leaves.contains("Decimal") {
            let decimals: Vec<&&Record> =
                fields.iter().filter(|f| head(f) == s("Decimal")).collect();
            let [decimal] = decimals[..] else {
                panic!("one decimal")
            };
            let scale = items(get(decimal, "decimal"))[1].clone();
            vec![set(
                decimal,
                &[("decimal", Value::Tuple(vec![Value::Int(38), scale]))],
            )]
        } else {
            let temporal: Vec<Record> = (fields.iter())
                .filter(|f| head(f) == s("Timestamp") || head(f) == s("UUID"))
                .map(|f| set(f, &[("meaning", Value::None)]))
                .collect();
            assert_eq!(temporal.len(), 2);
            temporal
        };
        for damaged in damages {
            assert!(matches!(
                rooted(changed(built.description(), &[damaged])),
                Err(SchemaError::Compiled(_))
            ));
        }
    }
}

/// Deletes the recorded program's project directory: a bundle's load and lowering read no
/// `.pietto` file and no `pietto.toml` (Python's `closed_read`), and their inputs (bytes and
/// the three records) hold no source text for `parse_source`, `check_project_parse_only` or
/// the semantic builders to reach (the forbid half, INDEX §4).
fn without_sources(built: &Built) {
    std::fs::remove_dir_all(&built.directory).expect("project removed");
}

/// tests/test_execution_nested_relations.py::test_literal_unnest_bundle_lowers_source_free
#[test]
fn test_literal_unnest_bundle_lowers_source_free() {
    for name in [
        "U1_cross",
        "U2_inner_true",
        "U3_inner_v_gt_10",
        "U4_left_true",
        "U5_left_v_gt_10",
    ] {
        let built = compiled(&format!("unnest/{name}"));
        without_sources(&built);
        let lowered = lower(&built.build).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(lowered.0.rendered.sql, built.sql(), "{name}");
        assert!(!nested_in(&lowered_contract(&lowered)));
        let plan = &lowered.0.request.verification.plan;
        assert_eq!(plan.unnests.len(), 1);
        verify_compiled_sql_plan(&pietto_emit::ports::CompletionPortImpl, plan)
            .unwrap_or_else(|_| panic!("{name}: plan"));
    }
}

/// tests/test_execution_nested_relations.py::test_s16_compiled_retained_unnest_lowers_source_free
#[test]
fn test_s16_compiled_retained_unnest_lowers_source_free() {
    for retained in ["sibling", "nested"] {
        let built = compiled(&format!("s16/{retained}"));
        without_sources(&built);
        let lowered = lower(&built.build).unwrap_or_else(|e| panic!("{e:?}"));
        let plan = &lowered.0.request.verification.plan;
        let [unnest] = &plan.unnests[..] else {
            panic!("one unnest")
        };
        assert_eq!(lowered.0.rendered.sql, built.sql());
        assert_eq!(shape(&lowered_contract(&lowered)), shape(&built.contract()));
        assert!(
            plan.references
                .values()
                .any(|r| format!("{r:?}") == format!("{:?}", unnest.collect))
        );
        let completed = records(&plan.ir.completed.root.description);
        let origin = collection_source(
            &completed,
            &addr(&Address::new(&unnest.source.kind, unnest.source.position)),
        )
        .expect("ok")
        .expect("an origin");
        let reference = &plan.references[&Arc::new(origin.address.clone())];
        assert_eq!(format!("{reference:?}"), format!("{:?}", unnest.collect));
        verify_compiled_sql_plan(&pietto_emit::ports::CompletionPortImpl, plan)
            .unwrap_or_else(|_| panic!("plan"));
    }
}

/// `_damaged(description, change)`.
fn damaged(description: &Description, change: &str) -> Description {
    let records = records(description);
    let collect = pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1);
    let mut uses: Vec<&Record> = (of_kind(&records, "expression_block_use"))
        .filter(|r| get(&records[at(get(r, "operation"))], "operator") == &collect)
        .collect();
    uses.sort_by_key(|r| r.address.position);
    let first = uses[0];
    let unit = &records[at(get(first, "producer"))];
    let operation = &records[at(get(first, "operation"))];
    let port = one(&records, "port", &[("source", addr(&operation.address))]);
    let reversed = |v: &Value| Value::Tuple(items(v).iter().rev().cloned().collect());
    let change_one =
        |record: &Record, fields: &[(&str, Value)]| changed(description, &[set(record, fields)]);
    match change {
        "producer_projection_row" => change_one(first, &[("producer", get(unit, "input").clone())]),
        "column" => change_one(first, &[("column", Value::Int(0))]),
        "ordering" => change_one(unit, &[("ordering", Value::Tuple(vec![]))]),
        "logical" => change_one(operation, &[("logical", pair("Int", "non_null"))]),
        "operand" => {
            let literal = records
                .keys()
                .find(|a| a.kind == "literal")
                .expect("a literal");
            change_one(
                operation,
                &[("operands", Value::Tuple(vec![addr(literal)]))],
            )
        }
        "port" => change_one(port, &[("logical", pair("collection", "nullable"))]),
        "output" => change_one(
            one(&records, "output", &[("port", addr(&port.address))]),
            &[("logical", pair("Int", "non_null"))],
        ),
        "second_reader" => change_one(uses[1], &[("producer", get(first, "producer").clone())]),
        "capture" => {
            let capture = of_kind(&records, "capture_use").next().expect("a capture");
            let mut result = description.clone();
            for (_, group) in &mut result.members {
                group.retain(|r| r.address != capture.address);
            }
            result
        }
        "children" => change_one(
            unit,
            &[
                ("outputs", reversed(get(unit, "outputs"))),
                ("projection", reversed(get(unit, "projection"))),
            ],
        ),
        other => panic!("{other}"),
    }
}

/// tests/test_execution_nested_relations.py::test_a_damaged_real_collect_bundle_is_refused_before_any_connection
#[test]
fn test_a_damaged_real_collect_bundle_is_refused_before_any_connection() {
    let mut builds: HashMap<&str, Built> = HashMap::new();
    for (shape, change, expected) in [
        (
            "top_k",
            "producer_projection_row",
            "COMPILED_EXPRESSION_BLOCK_USE",
        ),
        ("top_k", "column", "COMPILED_EXPRESSION_BLOCK_USE"),
        ("top_k", "ordering", "COMPILED_EXPRESSION_BLOCK_USE"),
        ("closed", "ordering", "COMPILED_RESULT_BOUNDARIES"),
        ("top_k", "logical", "COMPILED_COLLECT_LOGICAL"),
        ("top_k", "operand", "COMPILED_OPERATOR_ARITY"),
        ("top_k", "port", "COMPILED_OUTPUT_PORT"),
        ("ordered_parent", "port", "COMPILED_COLLECTION_PORT"),
        ("top_k", "output", "COMPILED_OUTPUT_PORT"),
        (
            "parallel",
            "second_reader",
            "COMPILED_RELATION_INVENTORY_CLOSURE",
        ),
        ("top_k", "capture", "COMPILED_INLINE_INVENTORY"),
        ("top_k", "children", "COMPILED_COLLECT_CHILDREN_DRIFT"),
    ] {
        let built = (builds.entry(shape)).or_insert_with(|| compiled(&format!("real/{shape}")));
        let result =
            rooted(damaged(built.description(), change)).and_then(|root| lower(&root).map(|_| ()));
        let Err(error) = result else {
            panic!("{shape} {change}: lowered")
        };
        assert_eq!(category(&error), expected, "{shape} {change}");
    }
}

/// tests/test_execution_nested_relations.py::test_a_nested_bundle_lowers_without_any_source_entry
#[test]
fn test_a_nested_bundle_lowers_without_any_source_entry() {
    let built = compiled("real/top_k");
    without_sources(&built);
    let lowered = lower(&built.build).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(lowered.0.rendered.sql, built.sql());
    assert_eq!(shape(&lowered_contract(&lowered)), shape(&built.contract()));
}

/// tests/test_execution_nested_relations.py::test_a_list_operation_bundle_lowers_to_the_live_statement
///
/// Every body under both policies: the loaded bundle lowers (`prepare_compiled_template`, which
/// runs `emit_compiled` on the bundle's slots) to the live bytes; one `("list", op)` operation per
/// list operation over a `value` read of a collection port; each element read reads its
/// Collect's let port. Then the forged records of the bind-safe build are refused.
#[test]
fn test_a_list_operation_bundle_lowers_to_the_live_statement() {
    use crate::forge::loaded_template;
    let operator = |r: &Record| items(get(r, "operator")).to_vec();
    for (label, operations) in [
        ("select", vec!["any", "len", "sum", "sum", "sum"]),
        ("left-join-carrier", vec!["any", "len", "sum"]),
        ("let-where", vec!["any", "len", "sum"]),
    ] {
        let mut last = None;
        for policy in ["preserve", "bind-safe"] {
            let built = compiled(&format!("listop/{label}/{policy}"));
            let live = pietto_exec::_project::project_execution_template::prepare_template(
                &artifact(&built.outcome),
            )
            .unwrap_or_else(|_| panic!("{label} {policy}: prepare_template"));
            let lowered = loaded_template(&live);
            let ArtifactFields::Compiled(compiled_artifact) = lowered.artifact.fields() else {
                panic!("a compiled artifact")
            };
            assert_eq!(
                compiled_artifact.rendered.sql,
                built.sql(),
                "{label} {policy}"
            );
            let records = records(built.description());
            let mut lists: Vec<String> = (of_kind(&records, "operation"))
                .filter(|r| operator(r)[0] == s("list"))
                .map(|r| format!("{:?}", operator(r)[1]))
                .collect();
            lists.sort();
            let mut expected: Vec<String> =
                operations.iter().map(|o| format!("{:?}", s(o))).collect();
            expected.sort();
            assert_eq!(lists, expected, "{label} {policy}");
            for list in of_kind(&records, "operation").filter(|r| operator(r)[0] == s("list")) {
                let read = &records[at(&items(get(list, "operands"))[0])];
                assert_eq!(get(read, "role"), &s("value"));
                assert_eq!(
                    items(get(&records[at(get(read, "port"))], "logical"))[0],
                    s("collection")
                );
            }
            for read in of_kind(&records, "read").filter(|r| get(r, "role") == &s("element")) {
                let r#use = &records[at(get(read, "use"))];
                assert_eq!(
                    get(&records[at(get(r#use, "operation"))], "operator"),
                    &pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
                );
                assert_eq!(
                    get(&records[at(get(read, "port"))], "owner"),
                    get(r#use, "producer")
                );
            }
            last = Some(built);
        }
        let built = last.expect("a build");
        let description = built.description();
        let records = records(description);
        let lists: Vec<&Record> = (of_kind(&records, "operation"))
            .filter(|r| operator(r)[0] == s("list"))
            .collect();
        let summed = *lists
            .iter()
            .find(|r| items(get(r, "operands")).len() == 3)
            .expect("a three-operand list");
        let refusal = refused(&changed(
            description,
            &[set(summed, &[("operator", pair("list", "len"))])],
        ));
        assert!(refusal.contains("OPERATOR_ARITY"), "{label}: {refusal}");
        // A test that reads itself is refused before the list body walk.
        let operands = items(get(summed, "operands")).to_vec();
        let test = (operands.iter())
            .find(|a| at(a).kind == "operation")
            .map(|a| &*records[at(a)])
            .expect("a test");
        let test_operands = items(get(test, "operands")).to_vec();
        let mut looped_operands = vec![addr(&test.address)];
        looped_operands.extend_from_slice(&test_operands[1..]);
        let looped = set(test, &[("operands", Value::Tuple(looped_operands))]);
        assert_eq!(
            refused(&changed(description, &[looped])),
            "COMPILED_EXPRESSION_CYCLE"
        );
        // A body that reaches its test along two paths reaches every element read below it twice.
        let (read, value) = (operands[0].clone(), operands[1].clone());
        let (element, literal) = (test_operands[0].clone(), test_operands[1].clone());
        let both = set(
            test,
            &[("operands", Value::Tuple(vec![element.clone(), value]))],
        );
        let twice = set(
            summed,
            &[(
                "operands",
                Value::Tuple(vec![read, addr(&test.address), addr(&test.address)]),
            )],
        );
        assert_eq!(
            refused(&changed(description, &[both, twice])),
            "COMPILED_ELEMENT_READ_SCOPE"
        );
        // A literal the test reads twice has no element read below it.
        let shared = set(
            test,
            &[
                ("operator", pair("membership", "in")),
                (
                    "operands",
                    Value::Tuple(vec![element.clone(), literal.clone(), literal.clone()]),
                ),
            ],
        );
        if let Err(error) =
            verify_description(&changed(description, &[shared]), &ExecArtifactPortImpl)
        {
            assert_ne!(category(&error), "COMPILED_ELEMENT_READ_SCOPE");
        }
        // Another list that reads this test's element read reaches it a second time; a test that
        // reads no element leaves its read in no list.
        let other = (lists.iter())
            .filter(|r| r.address != summed.address)
            .map(|r| {
                items(get(r, "operands"))
                    .last()
                    .expect("an operand")
                    .clone()
            })
            .find(|a| at(a).kind == "operation")
            .map(|a| records[at(&a)].clone())
            .expect("another list's test");
        let crossed = set(
            &other,
            &[(
                "operands",
                Value::Tuple(vec![
                    items(get(&other, "operands"))[0].clone(),
                    element.clone(),
                ]),
            )],
        );
        let orphaned = set(
            test,
            &[("operands", Value::Tuple(vec![literal.clone(), literal]))],
        );
        for forged in [crossed, orphaned] {
            assert_eq!(
                refused(&changed(description, &[forged])),
                "COMPILED_ELEMENT_READ_SCOPE",
                "{label}"
            );
        }
    }
}

/// tests/test_execution_nested_relations.py::test_compiled_facts_ir_and_plan_carry_the_collect_explicitly
///
/// `dataclasses.replace(plan, collects=damaged)`: a fresh `build_compiled_sql_plan` of the same IR
/// (its only owner, so `Arc::get_mut` holds) with the damaged collects, then verified.
#[test]
fn test_compiled_facts_ir_and_plan_carry_the_collect_explicitly() {
    use pietto_plan::_project::project_sql_plan::build_compiled_sql_plan;
    use pietto_results::_project::project_result_contract::{Raise, scalar_fields};

    let root = compiled("real/parallel").build;
    let lowered = lower(&root).unwrap_or_else(|e| panic!("{e:?}"));
    let plan = &lowered.0.request.verification.plan;
    let collect = pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1);
    let all = || root.records.values().map(|r| &**r);
    let collects: HashSet<&Address> = all()
        .filter(|r| r.address.kind == "operation" && get(r, "operator") == &collect)
        .map(|r| &r.address)
        .collect();
    let within = |r: &Record, name: &str, set: &HashSet<&Address>| {
        (get(r, name).address()).is_some_and(|a| set.contains(a))
    };
    let mut carriers: HashSet<&Address> = all()
        .filter(|r| r.address.kind == "port" && within(r, "source", &collects))
        .map(|r| &r.address)
        .collect();
    let more: Vec<&Address> = all()
        .filter(|r| match r.address.kind.as_str() {
            "read" => within(r, "port", &carriers),
            "port" => within(r, "source", &carriers),
            _ => false,
        })
        .map(|r| &r.address)
        .collect();
    carriers.extend(more);
    let more: Vec<&Address> = all()
        .filter(|r| r.address.kind == "port" && within(r, "source", &carriers))
        .map(|r| &r.address)
        .collect();
    carriers.extend(more);
    let facts = &plan.ir.completed.facts;
    let nested: HashSet<&Address> = (facts.iter())
        .filter(|f| f.nested.is_some())
        .map(|f| &*f.address)
        .collect();
    assert_eq!(nested, &collects | &carriers);
    for fact in facts.iter().filter(|f| f.nested.is_some()) {
        assert!(fact.realization.is_none());
        assert_eq!(fact.value_type.resolved_type.name, "<nested relation>");
        let Err(error) = fact.require_realization() else {
            panic!("realized")
        };
        assert_eq!(category(&error), "COMPILED_LOGICAL_ONLY_FACT");
    }
    let [first, second] = &plan.collects[..] else {
        panic!("two collects")
    };
    let closed = lower(&compiled("real/closed").build).unwrap_or_else(|e| panic!("{e:?}"));
    let other = &closed.0.request.verification.plan.collects[0];
    let port = pietto_emit::ports::CompletionPortImpl;
    for damaged in [
        vec![],
        vec![first.clone()],
        vec![first.clone(), first.clone()],
        vec![second.clone(), first.clone()],
        vec![other.clone(), second.clone()],
    ] {
        let mut fresh = build_compiled_sql_plan(&port, &plan.ir).expect("the same plan");
        Arc::get_mut(&mut fresh).expect("its only owner").collects = damaged;
        let Err(error) = verify_compiled_sql_plan(&port, &fresh) else {
            panic!("verified")
        };
        assert!(
            category(&error).starts_with("COMPILED_PLAN_COLLECT"),
            "{error:?}"
        );
    }
    // No scalar reader is open to a nested export yet: it refuses explicitly.
    match scalar_fields(&lowered_contract(&lowered)) {
        Err(Raise::Result(error)) => assert_eq!(error.category, "NESTED_UNAVAILABLE"),
        other => panic!("{other:?}"),
    }
}
