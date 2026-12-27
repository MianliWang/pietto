//! `tests/test_results_nested_relations.py`: nested (Collect) contracts, their v2 documents and
//! the flat readers that refuse them. Python's monkeypatched "admitting authority" (a stubbed
//! `verify_result_contract`) is a real one here: a VERIFIED PostgreSQL Collect
//! (`_pietto_results_nested.collected`), whose contract every verifier admits; a forged nested
//! leaf carries a real foreign Collect where Python's has `None` (`CollectRef` holds no `None`).

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_scalar_meaning::{ScalarMeaningBundle, acquire_scalar_meaning};
use pietto_emit::_project::project_sql_emission::emit_project_sql;
use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
use pietto_observe::_project::project_result_contract_pure_boundary::{
    DocumentLimits, FORMAT_V2, decode_contract, encode_document,
};
use pietto_project_core::_project::model::{ProjectResolvedTypeKind, ProjectRowFieldNullability};
use pietto_results::_project::project_result_binding::{
    _columns, Bound, Observed, ProducerNestedBinding, ProducerObservation, ProducerResultBinding,
    bind_producer, verify_producer_binding,
};
use pietto_results::_project::project_result_contract::{
    _SCALAR_KINDS, _nested_leaf, NestedShape, PiettoResultContract, Raise, ResultField,
    ResultShape, Roots, ScalarShape, Shape, build_result_contract, port_facts, scalar_fields,
    verify_result_contract,
};
use pietto_results::_project::project_result_contract_portable::export_result_contract;
use pietto_results::_project::project_result_ipc::contract_digest;
use pietto_results::_project::project_result_output::{
    _group, _nested_column, Column, GeneralOutput, NestedOutputColumn, OutputColumn, Upward,
    prepare_output, source_read_columns, verify_output,
};
use pietto_results::ports::{ExecutionChecks, UpwardObject, UpwardObjectMethods};
use pyvalue::json::{Key, Value as Json, dumps_canonical};
use pyvalue::json_read::{Hooks, loads_bytes};
use pyvalue::{PyInt, PyStr};

use pietto_compiled::_project::project_compiled_build::{build_compiled, view_labels};
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::{DescriptionCheckImpl, ExecArtifactPort, Refinement};
use pietto_emit::_project::project_sql_emission::EmissionArtifactBase;
use pietto_emit::_project::project_sql_emission::{CompiledEmissionArtifactBase, EmissionArtifact};
use pietto_emit::_project::project_sql_emission_ast::CompiledSQLQuery;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_results::{ResultGroupColumn, RowResultBody};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_compiled_schema::{QueryBundle, Value as Wire};
use pyvalue::json::DumpsOptions;

use crate::forge::{
    Graft, HIGH, LOW, bool_column, build_neutral, build_source, emission_input, int_column,
    numbered, project, swapped, text_column,
};
use crate::forge_l5fp_results::common::{At, at};

impl Graft for CompiledSQLQuery {
    /// The copy writes its own units.
    fn forge_copy(&self) -> Self {
        Self {
            request: self.request.clone(),
            units: self.units.clone(),
            nodes: self.nodes,
            written: Default::default(),
        }
    }
}

graftable! {
    NestedShape { collect, roots, fields }
    ProducerNestedBinding { field, column, count, children, nullable }
    GeneralOutput { artifact, contract, binding, units, columns, guarded, proven }
    NestedOutputColumn {
        original, field, ordinal, label, export, terminal, carrier, aliases, children
    }
    OutputColumn { original, field, ordinal, label, export, terminal, realization, source_field }
    ResultGroupColumn {
        ordinal, export, projection_port, read, output, stages, symbol, label, column, group,
        carriers, expression
    }
    RowResultBody {
        definition, boundaries, index, scan, columns, terminals, distinct, order, limit, r#final,
        symbol, cte_columns, predicate, aggregation, window, ordinal
    }
    CompiledEmissionArtifactBase {
        request, ast, rendered, original_requirements, generated_requirements, fixed_values,
        parameter_uses, proven
    }
}

const BASE: &str = "type Code = Text\ntype Note = Text\nshape Row:\n    id: Int\n    created: Int\n    note: Note | None\n    amount: Decimal(18, 4)\n    stamp: Timestamp\n    later: Timestamp | None\n    code: Code\nsource rows: Row = postgres.table(\"rows\")\ntable result:\n    from rows\n    select:\n        id\n        note\n        amount\n        stamp\n        later\n        code\n    order by created desc, id\n";

const NESTED: &str = "type Code = Text\nshape Row:\n    id: Int\n    created: Int\n    note: Text | None\n    amount: Decimal(18, 4)\n    stamp: Timestamp\n    code: Code\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nsource others: Row = postgres.table(\"others\")\nquery result:\n    let recent:\n        capture rows\n        from others\n        where others.id == rows.id\n        select:\n            note\n            amount\n            stamp\n            code\n        order by created desc, id\n        limit 3\n    let ids:\n        from others\n        select id\n        order by id\n    from rows\n    select:\n        id\n        recent_rows = collect recent\n        all_ids = collect ids\n        again = collect ids\n";

type Built = (Arc<Ast>, Verification, Arc<PiettoResultContract>);

/// `build_neutral` + `build_result_contract(checked, scalar_meaning=...)`.
fn built(name: &str, text: &str) -> Built {
    let (ast, checked) = build_neutral(name, text);
    let meaning = acquire_scalar_meaning(&ast, &checked).expect("meaning");
    let verification = Verification::ProjectSQLPlanVerification(checked);
    let contract = build_result_contract(&ast, &verification, Some(&meaning)).expect("contract");
    (ast, verification, contract)
}

fn nested_shape(leaf: &ResultField) -> &Arc<NestedShape> {
    match &leaf.shape {
        Shape::Nested(shape) => shape,
        Shape::Scalar(_) => panic!("a scalar leaf"),
    }
}

fn with_fields(
    contract: &Arc<PiettoResultContract>,
    fields: Vec<Arc<ResultField>>,
) -> Arc<PiettoResultContract> {
    graft_arc!(contract, shape = Arc::new(ResultShape { fields }))
}

/// `_nested_contract(contract)`: the second leaf becomes a collection of the first (its Collect
/// grafted from `donor`, a real nested leaf).
fn nested_contract(
    contract: &Arc<PiettoResultContract>,
    donor: &ResultField,
) -> Arc<PiettoResultContract> {
    let [first, second] = contract.shape.fields.as_slice() else {
        panic!("two leaves")
    };
    let shape = NestedShape {
        collect: nested_shape(donor).collect.clone(),
        roots: contract.roots.clone(),
        fields: vec![first.clone()],
    };
    let second = graft_arc!(second, shape = Shape::Nested(Arc::new(shape)));
    with_fields(contract, vec![first.clone(), second])
}

fn category(result: Result<impl Sized, Raise>) -> String {
    match result {
        Err(Raise::Result(error)) => error.category,
        Err(other) => panic!("raised {other:?}"),
        Ok(_) => "ACCEPTED".to_owned(),
    }
}

// -- JSON documents (`nested`, `_again`) ---------------------------------------------------

macro_rules! object {
    ($($k:literal: $v:expr),* $(,)?) => {
        Json::Object(vec![$((Key::Str(PyStr::from($k)), $v)),*])
    };
}

fn js(text: &str) -> Json {
    Json::Str(PyStr::from(text))
}

fn int(value: i64) -> Json {
    Json::Int(PyInt::from(value))
}

/// `d[name] = item` (a new key goes last, as in a dict).
fn put(value: &mut Json, name: &str, item: Json) {
    let Json::Object(items) = value else {
        panic!("not an object")
    };
    let key = Key::Str(PyStr::from(name));
    match items.iter_mut().find(|(k, _)| *k == key) {
        Some(entry) => entry.1 = item,
        None => items.push((key, item)),
    }
}

fn set_int(value: &mut Json, change: impl FnOnce(i64) -> i64) {
    let Json::Int(number) = value else {
        panic!("not an int")
    };
    *number = PyInt::from(change(number.decimal_unlimited().parse().expect("i64")));
}

/// `LET`.
fn let_owner() -> Json {
    object! {
        "identity": object! {
            "module": js("main.pietto"),
            "namespace": js("relation"),
            "kind": js("query"),
            "name": js("recent"),
        },
        "module_position": int(0),
        "declaration_position": int(4),
        "let_position": int(0),
    }
}

/// `nested(flat)`: keep the first flat leaf; collect all flat leaves under one let.
fn nested(flat: &Json) -> Json {
    use At::{I, K};
    let owner = let_owner();
    let mut doc = flat.clone();
    let Json::Array(children) = at(&mut doc, &[K("fields")]).clone() else {
        panic!("fields")
    };
    let element_output = object! {
        "kind": js("relation_output"),
        "position": int(40),
        "producer": int(41),
        "owner": owner.clone(),
        "field_count": int(children.len() as i64),
    };
    let children: Vec<Json> = (children.into_iter())
        .map(|mut child| {
            put(at(&mut child, &[K("identity")]), "owner", owner.clone());
            put(&mut child, "output", element_output.clone());
            let definition = object! { "kind": js("definition"), "position": int(0) };
            put(at(&mut child, &[K("port")]), "owner", definition);
            set_int(
                at(&mut child, &[K("port"), K("coordinate"), K("position")]),
                |p| p + 10,
            );
            child
        })
        .collect();
    put(at(&mut doc, &[K("ordering")]), "owner", owner.clone());
    put(at(&mut doc, &[K("output")]), "field_count", int(2));
    let output = at(&mut doc, &[K("output")]).clone();
    let mut top = at(&mut flat.clone(), &[K("fields"), I(0)]).clone();
    put(&mut top, "output", output.clone());
    let collection = object! {
        "ordinal": int(1),
        "label": js("recent"),
        "identity": object! {
            "owner": at(&mut doc, &[K("owner")]).clone(),
            "kind": js("relation_output"),
            "position": int(1),
            "name": js("recent"),
        },
        "port": object! {
            "coordinate": object! { "kind": js("export"), "position": int(1) },
            "owner": at(&mut top, &[K("port"), K("owner")]).clone(),
            "producer": Json::Null,
        },
        "output": output,
        "position": int(1),
        "kind": js("collection"),
        "element": object! {
            "owner": owner,
            "output": element_output,
            "multiplicity": js("bag"),
            "nullability": js("non_null"),
            "ordering": at(&mut doc, &[K("ordering")]).clone(),
            "field_count": int(children.len() as i64),
            "fields": Json::Array(children),
        },
        "nullability": js("non_null"),
        "declared_nullability": js("non_null"),
        "role": js("ordinary_row_value"),
        "provenance": object! {
            "kind": js("derived_expression"),
            "symbol": Json::Null,
            "location": object! {
                "path": js("main.pietto"),
                "line": int(14),
                "column": int(9),
                "end_line": int(14),
                "end_column": int(30),
            },
        },
    };
    put(&mut doc, "format", js(FORMAT_V2));
    put(&mut doc, "field_count", int(2));
    put(&mut doc, "fields", Json::Array(vec![top, collection]));
    put(&mut doc, "ordering", Json::Null);
    doc
}

/// `_again(flat)`: collect a second time; the same let repeats its element record.
fn again(flat: &Json) -> Json {
    use At::{I, K};
    let mut doc = nested(flat);
    let mut second = at(&mut doc, &[K("fields"), I(1)]).clone();
    put(&mut second, "ordinal", int(2));
    put(&mut second, "position", int(2));
    put(&mut second, "label", js("again"));
    put(at(&mut second, &[K("identity")]), "position", int(2));
    put(at(&mut second, &[K("identity")]), "name", js("again"));
    put(
        at(&mut second, &[K("port"), K("coordinate")]),
        "position",
        int(2),
    );
    let Json::Array(fields) = at(&mut doc, &[K("fields")]) else {
        panic!("fields")
    };
    fields.push(second);
    put(&mut doc, "field_count", int(3));
    put(at(&mut doc, &[K("output")]), "field_count", int(3));
    for i in 0..3 {
        put(
            at(&mut doc, &[K("fields"), I(i), K("output")]),
            "field_count",
            int(3),
        );
    }
    doc
}

fn fields_limit(fields: usize) -> DocumentLimits {
    DocumentLimits {
        fields,
        ..DocumentLimits::default()
    }
}

/// tests/test_results_nested_relations.py::test_leaf_budget_counts_top_level_and_child_leaves
#[test]
fn test_leaf_budget_counts_top_level_and_child_leaves() {
    let (ast, verification, contract) = built("nested_budget", BASE);
    let exported =
        export_result_contract(&ast, &contract, &verification, Default::default()).expect("export");
    let flat = exported.view.document().expect("document");
    let doc = nested(&flat);
    let data = encode_document(&doc, DocumentLimits::default()).expect("a valid v2 document");
    for total in [2, 7] {
        let small = fields_limit(total);
        assert_py_err!(encode_document(&doc, small), ContractDocumentError, "LIMIT");
        assert_py_err!(
            decode_contract(&data, small),
            ContractDocumentError,
            "LIMIT"
        );
    }
    decode_contract(&data, fields_limit(8)).expect("eight leaves");
    // A repeated element still carries, so counts, its child leaves.
    let twice = encode_document(&again(&flat), DocumentLimits::default()).expect("again");
    assert_py_err!(
        decode_contract(&twice, fields_limit(14)),
        ContractDocumentError,
        "LIMIT"
    );
    decode_contract(&twice, fields_limit(15)).expect("fifteen leaves");
}

/// tests/test_results_nested_relations.py::test_scalar_kinds_are_an_allowlist
///
/// Python narrows `_SCALAR_KINDS` by monkeypatch; the Rust allowlist is a constant, so the test
/// asserts its members and reads a leaf whose port kind is outside them as a scalar.
#[test]
fn test_scalar_kinds_are_an_allowlist() {
    use ProjectResolvedTypeKind as K;
    assert_eq!(_SCALAR_KINDS, &[K::Builtin, K::TypeAlias, K::Enum]);
    let (ast, verification, contract) = built("nested_kinds", NESTED);
    let recent = &contract.shape.fields[1];
    let canonical = port_facts(&recent.port).0.resolved_type.clone();
    assert_eq!(canonical.kind, K::NestedRelation);
    let scalar = graft_arc!(
        recent,
        shape = Shape::Scalar(Arc::new(ScalarShape {
            declared: None,
            canonical,
        }))
    );
    let mut fields = contract.shape.fields.clone();
    fields[1] = scalar;
    let bad = with_fields(&contract, fields);
    assert_py_err!(
        verify_result_contract(&ast, &bad, &verification),
        ResultError,
        "^FIELD$"
    );
}

/// tests/test_results_nested_relations.py::test_flat_readers_refuse_a_nested_contract_as_a_result_error
#[test]
fn test_flat_readers_refuse_a_nested_contract_as_a_result_error() {
    let (_, _, donor) = built("nested_donor", NESTED);
    for target in ["postgres", "mysql"] {
        let fixture = build_source(&format!("nested_readers_{target}"), target);
        let (ast, contract, artifact) = (&fixture.ast, &fixture.contract, &fixture.artifact);
        let verification = fixture.verification();
        let output = prepare_output(artifact, None).expect("output");
        let fields = scalar_fields(contract).expect("flat");
        assert!(
            fields
                .iter()
                .zip(&contract.shape.fields)
                .all(|(a, b)| Arc::ptr_eq(a, b))
        );
        let bad = nested_contract(contract, &donor.shape.fields[1]);
        assert_py_err!(scalar_fields(&bad), ResultError, "^NESTED_UNAVAILABLE$");
        let observed: Vec<Observed> = (fixture.observations().into_iter())
            .map(Observed::Scalar)
            .collect();
        let entries: Vec<(&str, String)> = vec![
            (
                "verify_output",
                category(verify_output(
                    &graft!(output, contract = bad.clone()),
                    artifact,
                    &bad,
                    None,
                )),
            ),
            (
                "producer_columns",
                category(_columns(&bad, artifact, None, None)),
            ),
            (
                "bind_producer",
                category(bind_producer(&bad, artifact, &observed, None, None)),
            ),
            (
                "verify_producer_binding",
                category(verify_producer_binding(
                    &graft!(fixture.producer, contract = bad.clone()),
                    &bad,
                    artifact,
                )),
            ),
            (
                "export_result_contract",
                category(export_result_contract(
                    ast,
                    &bad,
                    &verification,
                    Default::default(),
                )),
            ),
            ("contract_digest", category(contract_digest(ast, &bad))),
        ];
        for (name, category) in entries {
            assert_eq!(category, "FIELD", "{target} {name}");
        }
    }
}

/// `object()`: an opaque guard object (no check is reached before the nested refusal).
struct Opaque;
impl UpwardObject for Opaque {}
impl UpwardObjectMethods for Opaque {
    fn checks(&self) -> &dyn ExecutionChecks {
        unreachable!("an opaque object has no checks")
    }
}

/// A real VERIFIED PostgreSQL Collect output (`_pietto_results_nested.collected` with the `IBT`
/// children): `rows` (`renamed`) collecting `members`, the `kids` of each row (or every kid when
/// `closed`) in `seq` order; `ordered` adds the parent's own ORDER BY and LIMIT.
fn collected(name: &str, closed: bool, ordered: bool) -> Arc<GeneralOutput> {
    use At::{I, K};
    let mut text = "shape Kid:\n    parent: Int\n    seq: Int\n    i: Int\n    b: Bool | None\n    t: Text | None\n    seq_key = unique(seq)\nshape Row:\n    id: Int\nsource rows: Row = postgres.table(\"opaque.result.fixture\")\nsource kids: Kid = postgres.table(\"opaque.result.kids\")\nquery result:\n    let members:\n".to_owned();
    if !closed {
        text += "        capture rows\n";
    }
    text += "        from kids\n";
    if !closed {
        text += "        where kids.parent == rows.id\n";
    }
    text += "        select:\n            i\n            b\n            t\n        order by:\n            seq\n    from rows\n    select:\n        renamed = id\n        c = collect members\n";
    if ordered {
        text += "    order by:\n        rows.id desc\n    limit 4\n";
    }
    let (ast, checked) = build_neutral(name, &text);
    let parse = |data: Vec<u8>| loads_bytes(&data, &mut Hooks::default()).expect("json");
    let rows = [int_column("postgres", "id", "renamed", 64, (LOW, HIGH))];
    let kids = numbered(
        vec![
            int_column("postgres", "parent", "parent", 64, (LOW, HIGH)),
            int_column("postgres", "seq", "seq", 64, (LOW, HIGH)),
            int_column("postgres", "i", "i", 64, (LOW, HIGH)),
            bool_column("postgres", "b", "b"),
            text_column("postgres", "t", "t", 256, 256),
        ],
        |i| i >= 3,
    );
    let mut document = parse(emission_input("postgres", &rows));
    let mut source = at(&mut document, &[K("sources"), I(0)]).clone();
    let kid_fields = at(
        &mut parse(emission_input("postgres", &kids)),
        &[K("sources"), I(0), K("fields")],
    )
    .clone();
    put(&mut source, "fields", kid_fields);
    put(at(&mut source, &[K("selector")]), "name", js("kids"));
    put(at(&mut source, &[K("relation")]), "name", js("kids"));
    let Json::Array(sources) = at(&mut document, &[K("sources")]) else {
        panic!("sources")
    };
    sources.push(source);
    let Json::Array(environment) = at(&mut document, &[K("environment")]) else {
        panic!("environment")
    };
    environment.push(object! {
        "key": js("identifier_case"),
        "scope": js("statement"),
        "value": js("quoted_exact"),
    });
    let encoded = dumps_canonical(&document).expect("encode");
    let meaning: Arc<ScalarMeaningBundle> =
        acquire_scalar_meaning(&ast, &checked).expect("meaning");
    let outcome = emit_project_sql(&ast, &checked, &encoded, None, Some(meaning));
    assert_eq!(outcome.status, "VERIFIED", "{name}: {:?}", outcome.blockers);
    let artifact = InspectionArtifact::Project(outcome.artifact.clone().expect("artifact"));
    prepare_output(&artifact, None).expect("output")
}

/// What `bind_postgres_output(output, DESCRIPTION)` observes of `collected`'s columns: `renamed`
/// and the collected `c` (its `child_count` and the `i`, `b`, `t` arrays).
fn nested_observed() -> Vec<Observed> {
    let renamed = int_column("postgres", "id", "renamed", 64, (LOW, HIGH)).observation;
    let mut count = ProducerObservation::new(1, "c", "postgres", "pg_int8");
    (count.lower, count.upper) = (Some(0), Some(1 << 20));
    count.domain = "child_count".to_owned();
    let i = int_column("postgres", "i", "i", 64, (LOW, HIGH)).observation;
    let mut b = bool_column("postgres", "b", "b").observation;
    b.ordinal = 1;
    let mut t = text_column("postgres", "t", "t", 256, 256).observation;
    t.ordinal = 2;
    vec![
        Observed::Scalar(renamed),
        Observed::Nested(count, vec![i, b, t]),
    ]
}

fn bind_nested(output: &Arc<GeneralOutput>) -> Arc<ProducerResultBinding> {
    bind_producer(
        &output.contract,
        &output.artifact,
        &nested_observed(),
        None,
        Some(output.clone()),
    )
    .expect("a nested binding")
}

fn bound_nested(producer: &ProducerResultBinding) -> &Arc<ProducerNestedBinding> {
    match &producer.fields[1] {
        Bound::Nested(bound) => bound,
        Bound::Field(_) => panic!("a scalar binding"),
    }
}

fn nested_column(output: &GeneralOutput) -> &Arc<NestedOutputColumn> {
    match &output.columns[1] {
        Column::Nested(column) => column,
        Column::Output(_) => panic!("a scalar column"),
    }
}

fn flat_column(output: &GeneralOutput) -> &Arc<OutputColumn> {
    match &output.columns[0] {
        Column::Output(column) => column,
        Column::Nested(_) => panic!("a nested column"),
    }
}

/// tests/test_results_nested_relations.py::test_flat_readers_refuse_explicitly_behind_an_admitting_authority
///
/// The admitting authority is a real Collect (PostgreSQL only: MySQL has no Collect, so its flat
/// readers are reached through the output view's join point alone). `delivery.layout` is
/// pietto-jobs' (above this crate).
#[test]
fn test_flat_readers_refuse_explicitly_behind_an_admitting_authority() {
    let output = collected("nested_admitting", false, false);
    let (contract, artifact) = (&output.contract, &output.artifact);
    let producer = bind_nested(&output);
    let flat = graft!(producer, output = None);
    for (name, result) in [
        (
            "producer_columns",
            category(_columns(contract, artifact, None, None)),
        ),
        (
            "bind_producer",
            category(bind_producer(
                contract,
                artifact,
                &nested_observed(),
                None,
                None,
            )),
        ),
        (
            "verify_producer_binding",
            category(verify_producer_binding(&flat, contract, artifact)),
        ),
    ] {
        assert_eq!(result, "NESTED_UNAVAILABLE", "{name}");
    }
    let leaf = &contract.shape.fields[1];
    for target in ["postgres", "mysql"] {
        // prepare_output's join point: a nested leaf over a flat statement's column.
        let fixture = build_source(&format!("nested_admitting_{target}"), target);
        let view = prepare_output(&fixture.artifact, None).expect("output");
        let original = &flat_column(&view).original;
        let terminal = view.units.last().expect("a unit");
        assert_py_err!(
            _nested_column(original, leaf, terminal),
            ResultError,
            "^OUTPUT_COLUMNS$"
        );
    }
    // verify_output's join point: a scalar column supplied for the nested leaf.
    let scalar = Column::Output(flat_column(&output).clone());
    let supplied = graft!(output, columns = vec![output.columns[0].clone(), scalar]);
    assert_py_err!(
        verify_output(&supplied, artifact, contract, None),
        ResultError,
        "^OUTPUT_COLUMNS$"
    );
}

/// `ids.shape.owner` etc.: `base`'s roots with one part taken from `donor`.
fn roots_with(base: &Roots, donor: &Roots, part: &str) -> Roots {
    let (
        Roots::Project {
            owner,
            output,
            multiplicity,
            ordering,
        },
        Roots::Project {
            owner: other_owner,
            output: other_output,
            ordering: other_ordering,
            ..
        },
    ) = (base, donor)
    else {
        panic!("plan roots")
    };
    let mut roots = (
        owner.clone(),
        output.clone(),
        *multiplicity,
        ordering.clone(),
    );
    match part {
        "owner" => roots.0 = other_owner.clone(),
        "output" => roots.1 = other_output.clone(),
        "ordering" => roots.3 = other_ordering.clone(),
        _ => roots.3 = None,
    }
    Roots::Project {
        owner: roots.0,
        output: roots.1,
        multiplicity: roots.2,
        ordering: roots.3,
    }
}

/// Leaves replaced by position.
type Changes = Vec<(usize, Arc<ResultField>)>;

/// `_damaged(contract, foreign)` (`child_list`: a list where Python keeps a tuple, and
/// `element_multiplicity`: the string `"bag"` where the roots hold the enum member, are
/// type-enforced: `Vec` and `ProjectJoinedRowMultiplicity`).
fn damaged(
    contract: &PiettoResultContract,
    foreign: &PiettoResultContract,
) -> Vec<(&'static str, Changes)> {
    let [top, recent, ids, again] = contract.shape.fields.as_slice() else {
        panic!("four leaves")
    };
    let shape = nested_shape(recent);
    let ids_shape = nested_shape(ids);
    let children = &shape.fields;
    let element = |shape: NestedShape| {
        vec![(
            1,
            graft_arc!(recent, shape = Shape::Nested(Arc::new(shape))),
        )]
    };
    let child = |position: usize, leaf: Arc<ResultField>| {
        let mut fields = children.clone();
        fields[position] = leaf;
        element(graft!(shape, fields = fields))
    };
    let roots = |part| {
        graft!(
            shape,
            roots = roots_with(&shape.roots, &ids_shape.roots, part)
        )
    };
    let (first, second) = (&children[0], &children[1]);
    let rest = children[2..].to_vec();
    let foreign_recent = &foreign.shape.fields[1];
    let nullable = ProjectRowFieldNullability::Nullable;
    vec![
        (
            "child_deleted",
            element(graft!(
                shape,
                fields = children[..children.len() - 1].to_vec()
            )),
        ),
        (
            "child_duplicated",
            element(graft!(
                shape,
                fields = [children.clone(), vec![first.clone()]].concat()
            )),
        ),
        (
            "children_swapped",
            element(graft!(shape, fields = swapped(children, 0, 1))),
        ),
        (
            "children_swapped_renumbered",
            element(graft!(
                shape,
                fields = [
                    vec![
                        graft_arc!(second, ordinal = 0),
                        graft_arc!(first, ordinal = 1)
                    ],
                    rest.clone()
                ]
                .concat()
            )),
        ),
        ("element_owner", element(roots("owner"))),
        ("element_output", element(roots("output"))),
        ("element_ordering", element(roots("ordering"))),
        ("element_ordering_none", element(roots("none"))),
        (
            "element_collect",
            element(graft!(shape, collect = ids_shape.collect.clone())),
        ),
        (
            "repeated_collect",
            vec![(
                3,
                graft_arc!(again, shape = Shape::Nested(ids_shape.clone())),
            )],
        ),
        (
            "container_nullability",
            vec![(1, graft_arc!(recent, nullability = nullable))],
        ),
        (
            "container_meaning",
            vec![(1, graft_arc!(recent, meaning = children[2].meaning.clone()))],
        ),
        (
            "foreign_child_port",
            child(
                0,
                graft_arc!(
                    first,
                    port = nested_shape(foreign_recent).fields[0].port.clone()
                ),
            ),
        ),
        ("foreign_element", vec![(1, foreign_recent.clone())]),
        (
            "child_meaning",
            child(2, graft_arc!(children[2], meaning = None)),
        ),
        (
            "child_nullability",
            child(
                0,
                graft_arc!(first, nullability = ProjectRowFieldNullability::NonNull),
            ),
        ),
        (
            "child_nested",
            child(
                0,
                graft_arc!(first, shape = Shape::Nested(ids_shape.clone())),
            ),
        ),
        (
            "nested_on_scalar_port",
            vec![(0, graft_arc!(top, shape = Shape::Nested(shape.clone())))],
        ),
        (
            "scalar_on_nested_port",
            vec![(
                1,
                graft_arc!(
                    recent,
                    shape = Shape::Scalar(Arc::new(ScalarShape {
                        declared: None,
                        canonical: port_facts(&recent.port).0.resolved_type.clone(),
                    }))
                ),
            )],
        ),
    ]
}

/// tests/test_results_nested_relations.py::test_verify_refuses_each_damaged_collection_as_field
#[test]
fn test_verify_refuses_each_damaged_collection_as_field() {
    let (ast, verification, contract) = built("nested_real", NESTED);
    let (_, _, foreign) = built("nested_foreign", NESTED);
    verify_result_contract(&ast, &contract, &verification).expect("the real contract");
    let cases = damaged(&contract, &foreign);
    assert_eq!(cases.len(), 19);
    for (name, changes) in cases {
        let mut fields = contract.shape.fields.clone();
        for (position, leaf) in changes {
            fields[position] = leaf;
        }
        let bad = with_fields(&contract, fields);
        assert_eq!(
            category(verify_result_contract(&ast, &bad, &verification)),
            "FIELD",
            "{name}"
        );
    }
}

/// tests/test_results_nested_relations.py::test_build_refuses_a_broken_lineage_or_meaning
///
/// Python injects both faults into the build; here they are real inputs to its consumer
/// `_nested_leaf` (the build verifies a bundle against its own plan first). A child Timestamp
/// without its meaning: another build's bundle, which has no entry for this plan's ports. A port
/// that carries no Collect read (`collect_of`'s ValueError): the scalar export `id`.
#[test]
fn test_build_refuses_a_broken_lineage_or_meaning() {
    let (ast, verification, contract) = built("nested_broken", NESTED);
    let (_, _, foreign) = built("nested_broken_foreign", NESTED);
    let bundle = foreign.scalar_meaning.clone().expect("a bundle");
    let recent = &contract.shape.fields[1];
    assert_eq!(
        category(_nested_leaf(
            &ast,
            &verification,
            1,
            &recent.port,
            Some(&bundle)
        )),
        "MEANING_UNAVAILABLE"
    );
    let top = &contract.shape.fields[0];
    assert_py_err!(
        _nested_leaf(&ast, &verification, 0, &top.port, None),
        ResultError,
        "NESTED_ELEMENT"
    );
}

/// tests/test_results_nested_relations.py::test_a_coordinated_binding_change_is_refused
///
/// `count_bool` (`lower=False`) and `column` (a scalar output column as the nested binding's
/// column) are type-enforced: `Option<i64>` and `Arc<NestedOutputColumn>`.
#[test]
fn test_a_coordinated_binding_change_is_refused() {
    let output = collected("nested_coordinated", false, false);
    let producer = bind_nested(&output);
    let bound = bound_nested(&producer);
    let children = &bound.children;
    let child = &children[0];
    let count = |change: fn(&mut ProducerObservation)| {
        let mut count = bound.count.clone();
        change(&mut count);
        graft!(bound, count = count)
    };
    let observation = |change: fn(&mut ProducerObservation)| {
        let mut observation = child.observation.clone();
        change(&mut observation);
        observation
    };
    let with_children = |children: Vec<_>| graft!(bound, children = children);
    let first_child = |changed| [vec![changed], children[1..].to_vec()].concat();
    let damaged: Vec<(&str, ProducerNestedBinding, &str)> = vec![
        (
            "count_upper",
            count(|c| c.upper = Some((1 << 20) - 1)),
            "PRODUCER_OBSERVATION",
        ),
        (
            "count_storage",
            count(|c| c.storage = "pg_int4".to_owned()),
            "PRODUCER_OBSERVATION",
        ),
        (
            "container_nullable",
            graft!(bound, nullable = true),
            "PRODUCER_OBSERVATION",
        ),
        (
            "child_range",
            with_children(first_child(graft_arc!(
                child,
                observation = observation(|o| o.upper = Some(5))
            ))),
            "PRODUCER_OBSERVATION",
        ),
        (
            "child_nullable",
            with_children(first_child(graft_arc!(child, nullable = true))),
            "PRODUCER_OBSERVATION",
        ),
        (
            "children_swapped",
            with_children(swapped(children, 0, 1)),
            "PRODUCER_FIELDS",
        ),
        (
            "child_dropped",
            with_children(children[..children.len() - 1].to_vec()),
            "PRODUCER_FIELDS",
        ),
        (
            "child_repeated",
            with_children(vec![child.clone(), child.clone(), children[2].clone()]),
            "PRODUCER_FIELDS",
        ),
    ];
    for (name, changed, expected) in damaged {
        let fields = vec![producer.fields[0].clone(), Bound::Nested(Arc::new(changed))];
        let forged = graft!(producer, fields = fields);
        assert_eq!(
            category(verify_producer_binding(
                &forged,
                &output.contract,
                &output.artifact
            )),
            expected,
            "{name}"
        );
    }
    let flat = graft!(
        producer,
        fields = vec![producer.fields[0].clone(), producer.fields[0].clone()]
    );
    assert_py_err!(
        verify_producer_binding(&flat, &output.contract, &output.artifact),
        ResultError,
        "^PRODUCER_FIELDS$"
    );
}

/// tests/test_results_nested_relations.py::test_a_damaged_carrier_descriptor_is_refused
#[test]
fn test_a_damaged_carrier_descriptor_is_refused() {
    let output = collected("nested_descriptor", false, false);
    let flat = flat_column(&output);
    let column = nested_column(&output);
    let children = &column.children;
    let strings = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let nested = |column: NestedOutputColumn| Column::Nested(Arc::new(column));
    let first_child = |changed| {
        nested(graft!(
            column,
            children = [vec![changed], children[1..].to_vec()].concat()
        ))
    };
    let damaged: Vec<(&str, Column, &str)> = vec![
        (
            "carrier",
            nested(graft!(column, carrier = "pg_json_v1".to_owned())),
            "OUTPUT_CARRIER",
        ),
        (
            "aliases",
            nested(graft!(column, aliases = strings(&["c", "b", "i", "t"]))),
            "OUTPUT_CARRIER",
        ),
        (
            "alias_dropped",
            nested(graft!(column, aliases = strings(&["c", "i", "b"]))),
            "OUTPUT_CARRIER",
        ),
        (
            "child_dropped",
            nested(graft!(
                column,
                children = children[..children.len() - 1].to_vec()
            )),
            "OUTPUT_CARRIER",
        ),
        (
            "children_swapped",
            nested(graft!(column, children = swapped(children, 0, 1))),
            "OUTPUT_COLUMNS",
        ),
        (
            "child_realization",
            first_child(graft_arc!(
                children[0],
                realization = children[1].realization.clone()
            )),
            "OUTPUT_REALIZATION",
        ),
        (
            "child_terminal",
            first_child(graft_arc!(children[0], terminal = column.terminal.clone())),
            "OUTPUT_COLUMNS",
        ),
        ("as_scalar", Column::Output(flat.clone()), "OUTPUT_COLUMNS"),
    ];
    let first = output.columns[0].clone();
    for (name, supplied, expected) in damaged {
        let forged = graft!(output, columns = vec![first.clone(), supplied]);
        assert_eq!(
            category(verify_output(
                &forged,
                &output.artifact,
                &output.contract,
                None
            )),
            expected,
            "{name}"
        );
    }
    // Another real Collect's descriptor is not this statement's.
    let other = collected("nested_descriptor_closed", true, false);
    let forged = graft!(output, columns = vec![first, other.columns[1].clone()]);
    assert_py_err!(
        verify_output(&forged, &output.artifact, &output.contract, None),
        ResultError,
        "^OUTPUT_COLUMNS$"
    );
}

/// tests/test_results_nested_relations.py::test_every_still_flat_reader_refuses_a_real_collect_output
///
/// This crate's readers; `bind_native_projection` and `prepare_execution` are pietto-exec's and
/// `delivery.layout` pietto-jobs' (above this crate).
#[test]
fn test_every_still_flat_reader_refuses_a_real_collect_output() {
    let output = collected("nested_still_flat", false, false);
    let (artifact, contract) = (&output.artifact, &output.contract);
    let guard: Upward = Arc::new(Opaque);
    let guarded = Arc::new(graft!(output, guarded = Some(guard)));
    for (name, result) in [
        (
            "producer_columns",
            category(_columns(contract, artifact, None, None)),
        ),
        (
            "guarded_output",
            category(verify_output(&guarded, artifact, contract, None)),
        ),
        (
            "guarded_columns",
            category(_columns(contract, artifact, None, Some(&guarded))),
        ),
        (
            "source_read_columns",
            category(source_read_columns(&output)),
        ),
    ] {
        assert_eq!(result, "NESTED_UNAVAILABLE", "{name}");
    }
}

/// pietto-exec's port as pietto-compiled's tests stand it in (`tests/common/mod.rs`): an
/// unguarded root reads only `inspect` and `identifier`.
struct Exec;
impl ExecArtifactPort for Exec {
    type BindingError = ();
    type CompiledGuardedArtifact = ();
    type CompiledPendingGuardScope = ();
    type GuardedArtifact = ();
    type GuardedPreparation = ();
    type RefinedQuery = ();
    fn inspect(&self, artifact: &EmissionArtifactBase, _: Option<&()>) -> Result<Vec<String>, ()> {
        Ok(view_labels(artifact))
    }
    fn identifier(&self, value: &str, family: &str) -> Result<String, String> {
        let long = match family {
            "postgres" => value.len() > 63,
            "mysql" => value.chars().count() > 64,
            _ => true,
        };
        if long || value.is_empty() || value.contains('\0') {
            return Err("SOURCE_IDENTIFIER".into());
        }
        let quote = if family == "postgres" { "\"" } else { "`" };
        Ok(format!(
            "{quote}{}{quote}",
            value.replace(quote, &quote.repeat(2))
        ))
    }
    fn verify_scope(
        &self,
        _: &Arc<pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission>,
        _: &[Arc<pietto_plan::_project::project_sql_plan::CompiledSQLSingleMatch>],
        _: &[Arc<pietto_plan::_project::project_sql_plan::CompiledSQLSingleMatch>],
    ) -> Result<(), Raised> {
        unreachable!("an unguarded root")
    }
    fn verify_refinement(
        &self,
        _: &(),
        _: &EmissionArtifactBase,
        _: Option<&()>,
    ) -> Result<Refinement, Raised> {
        unreachable!("no refinement")
    }
}

/// `compiled_template(directory, entry="bundle")`'s contract: `build_source`'s statement built
/// as a compiled root (pietto-compiled's `supported_compatibility()` fixture) and emitted.
fn compiled_contract(name: &str) -> (Verification, Arc<PiettoResultContract>) {
    let fixture = build_source(name, "postgres");
    let InspectionArtifact::Project(project) = &fixture.artifact else {
        panic!("a project artifact")
    };
    let base = project.base().expect("an exact artifact");
    let compatibility = compatibility();
    let check = Arc::new(DescriptionCheckImpl(Exec));
    let built =
        build_compiled(&base.arena, base, None, None, &Exec, compatibility, check).expect("built");
    let (artifact, _) = emit_compiled(&built, &[], None, &Exec).expect("emitted");
    built.bundle.get_or_init(|| {
        Arc::new(QueryBundle {
            payload: Vec::new(),
            pin: "0".repeat(64),
            producer: String::new(),
            compatibility: String::new(),
        })
    });
    let verification =
        Verification::CompiledSQLPlanVerification(artifact.request.verification.clone());
    let contract = build_result_contract(&Ast::default(), &verification, None).expect("contract");
    (verification, contract)
}

/// pietto-compiled's `supported_compatibility()` fixture.
fn compatibility() -> Vec<Wire> {
    let raw = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../pietto-compiled/tests/fixtures/compatibility.json"
    ))
    .expect("compatibility");
    let Json::Array(items) = loads_bytes(&raw, &mut Hooks::default()).expect("json") else {
        panic!("a list")
    };
    (items.iter())
        .map(|item| match item {
            Json::Int(i) => Wire::Int(i.decimal_unlimited().parse().expect("i64")),
            Json::Str(s) => Wire::str(s.as_str().expect("utf-8")),
            other => panic!("compatibility item {other:?}"),
        })
        .collect()
}

/// tests/test_results_nested_relations.py::test_compiled_digest_names_a_collection_by_the_v2_document
///
/// The compiled branch of `contract_digest` verifies first: a nested contract on a flat compiled
/// authority, and a collection inside a collection, are refused `FIELD`. The v2 digests Python
/// computes behind a stubbed verifier have no Rust seam (no monkeypatch); a real compiled
/// Collect's v2 digest is `test_a_real_compiled_collection_digest_is_its_v2_document`'s.
#[test]
fn test_compiled_digest_names_a_collection_by_the_v2_document() {
    let (verification, compiled) = compiled_contract("nested_compiled");
    let Verification::CompiledSQLPlanVerification(checked) = &verification else {
        panic!("a compiled authority")
    };
    let ast = Ast::default();
    let expected = format!(
        r#"{{"fields": [[0, "renamed", "builtin", "Int", "non_null", null], [1, "other", "builtin", "Int", "nullable", null]], "format": "pietto.compiled-result-contract.v1", "multiplicity": ["bag"], "pin": "{}", "query": {{"ref": ["entry", 0]}}}}"#,
        checked.completed.root.bundle.get().expect("a bundle").pin
    );
    let document = loads_bytes(expected.as_bytes(), &mut Hooks::default()).expect("json");
    let options = DumpsOptions {
        ensure_ascii: true,
        sort_keys: true,
        allow_nan: true,
        compact: true,
    };
    let text = pyvalue::json::dumps(&document, &options).expect("dumps");
    let digest = pyvalue::hashlib::sha256_digest(text.as_str().expect("ascii").as_bytes());
    assert_eq!(contract_digest(&ast, &compiled).expect("v1"), digest);
    let (_, _, donor) = built("nested_compiled_donor", NESTED);
    let bad = nested_contract(&compiled, &donor.shape.fields[1]);
    assert_py_err!(contract_digest(&ast, &bad), ResultError, "FIELD");
    let [first, nested] = bad.shape.fields.as_slice() else {
        panic!("two leaves")
    };
    let inner = graft!(nested_shape(nested), fields = vec![nested.clone()]);
    let twice = graft_arc!(nested, shape = Shape::Nested(Arc::new(inner)));
    let deeper = with_fields(&bad, vec![first.clone(), twice]);
    assert_py_err!(contract_digest(&ast, &deeper), ResultError, "FIELD");
}

/// The files `_pietto_execution_api.write_nested_unnest(tmp, "C7_parent_order_limit", leaves)`
/// writes (`tests/fixtures/forge_l5fp_results.json`, dumped by `stage2/prep/l5fp-results/
/// dump_results_fixtures.py` under the 0.2.3 oracle), emitted for the `result` query on
/// PostgreSQL under the preserve policy (`emit_project`).
fn c7_artifact(leaves: &str) -> Arc<dyn EmissionArtifact> {
    let all = loads_bytes(
        include_bytes!("../fixtures/forge_l5fp_results.json"),
        &mut Hooks::default(),
    )
    .expect("fixture JSON");
    let get = |value: &Json, key: &str| -> Json {
        let Json::Object(pairs) = value else {
            panic!("not an object")
        };
        (pairs.iter())
            .find(|(k, _)| *k == Key::Str(PyStr::from(key)))
            .unwrap_or_else(|| panic!("{key}"))
            .1
            .clone()
    };
    let files = get(&all, &format!("c7/{leaves}"));
    let Json::Str(main) = get(&files, "main.pietto") else {
        panic!("main.pietto")
    };
    let root = project("c7", main.as_str().expect("UTF-8"));
    let Json::Str(contract) = get(&files, "contract.json") else {
        panic!("contract.json")
    };
    std::fs::write(
        root.join("contract.json"),
        contract.as_str().expect("UTF-8"),
    )
    .expect("contract");
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let owner = (context.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("a result owner");
    let Outcome::EmissionOutcome(outcome) = _emit_owner(
        &context,
        owner,
        "postgres",
        ProjectSQLLiteralPolicy::PreserveLiterals,
        false,
    ) else {
        panic!("not an emission outcome")
    };
    assert_eq!(outcome.status, "VERIFIED", "{leaves}");
    outcome.artifact.clone().expect("artifact")
}

/// tests/test_results_nested_relations.py::test_parent_order_limit_rebases_only_the_count_carrier
///
/// Both leaf sets: the project artifact and its compiled twin (`build_compiled`, then
/// `emit_compiled`, with pietto-compiled's `Exec` stand-in)
/// render the same SQL and prepare the same descriptor; a compiled result body whose count
/// carrier names the group's export again (the formerly accepted projection subject) is
/// refused. `bind_stored_output` is pietto-exec's (above this crate).
#[test]
fn test_parent_order_limit_rebases_only_the_count_carrier() {
    use pietto_emit::_project::project_sql_emission_ast::Unit;
    use pietto_emit::_project::project_sql_emission_inspection::InspectionColumn as I;
    use pietto_emit::py::ResultColumnOrResultGroupColumn as R;
    for leaves in [
        "Int,Bool,Text",
        "Int,Bool,Text,Float,Decimal,Date,Timestamp,UUID",
    ] {
        let project = c7_artifact(leaves);
        let artifact = project.base().expect("an exact artifact");
        let compatibility = compatibility();
        let check = Arc::new(DescriptionCheckImpl(Exec));
        let built = build_compiled(
            &artifact.arena,
            artifact,
            None,
            None,
            &Exec,
            compatibility,
            check,
        )
        .expect("built");
        let (compiled, _) = emit_compiled(&built, &[], None, &Exec).expect("emitted");
        assert_eq!(compiled.rendered.sql, artifact.rendered.sql);
        for current in [
            InspectionArtifact::Project(project.clone()),
            InspectionArtifact::Compiled(compiled.clone()),
        ] {
            let output = prepare_output(&current, None).expect("output");
            let column = nested_column(&output);
            let Some(group) = _group(&column.original) else {
                panic!("{leaves}: a carried group")
            };
            let I::Result(R::ResultGroupColumn(original)) = &column.original else {
                panic!("{leaves}: the result body's group column")
            };
            assert_eq!(
                original.carriers.len(),
                1 + group.collect.child_refs().len()
            );
            assert!(
                (original.carriers[1..].iter())
                    .zip(group.collect.child_refs())
                    .all(|(carrier, child)| carrier.2 == child)
            );
            let Shape::Nested(shape) = &column.field.shape else {
                panic!("a collected leaf")
            };
            assert_eq!(column.children.len(), shape.fields.len());
        }
        // The formerly accepted projection subject is invalid at the final boundary.
        let Some(Unit::Result(body)) = compiled.ast.units.last() else {
            panic!("a result body")
        };
        let R::ResultGroupColumn(original) = &body.columns[1] else {
            panic!("the group column")
        };
        let group = original.group.clone().expect("a carried group");
        assert!(group.export.plan_ref() != original.export.plan_ref());
        let (alias, name, _) = original.carriers[0].clone();
        let mut carriers = original.carriers.clone();
        carriers[0] = (alias, name, group.export.plan_ref());
        let bad_column = graft_arc!(original, carriers = carriers);
        let bad_body = graft_arc!(
            body,
            columns = vec![body.columns[0].clone(), R::ResultGroupColumn(bad_column)]
        );
        let mut units = compiled.ast.units.clone();
        *units.last_mut().expect("a body") = Unit::Result(bad_body);
        let bad = graft_arc!(compiled, ast = graft_arc!(compiled.ast, units = units));
        assert_py_err!(
            prepare_output(&InspectionArtifact::Compiled(bad), None),
            ValueError
        );
    }
}
