//! `tests/test_harness_plan_portability.py`: portable input, correspondence and raw-read
//! refusals (the forged-document rows).

use std::sync::Arc;

use pietto_ast::ast_nodes::Expr;
use pietto_observe::_project::project_sql_plan_portable_schema::{
    Data, Document, MAX_RECORDS, Record, Tag, Value,
};
use pietto_observe::_project::project_sql_plan_pure_boundary::{
    Inspection, Outcome, Status, decode_project_sql_plan_mapping,
    evaluate_project_sql_plan_document, parse_project_sql_plan_document,
};
use pietto_plan::_project::project_sql_plan::{ProjectSQLDemand, predicate_expression};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy as P;
use pietto_plan::_project::project_sql_plan_literals::{
    ProjectSQLLiteralContext, ProjectSQLLiteralPosition,
};
use pietto_plan::_project::project_sql_plan_portable::{
    _corresponds, Key, Portable, PortableRaise, ProjectSQLPlanPortable, RuntimeIssue,
    build_project_sql_plan_portable, verify_project_sql_plan_portable,
};
use pietto_plan::_project::project_sql_plan_target_assessment::{
    ProjectSQLTargetAssessmentVerification, build_project_sql_target_assessment,
    inspect_project_sql_target_assessment, prepare_project_sql_target_request,
    verify_project_sql_target_assessment,
};
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;
use pietto_semantic::forge_counters::calls;
use pietto_semantic::semantic::capability_facts::{CapabilityFact, CapabilitySupport};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileIdentity, CapabilityProfileKind, CapabilityProfileReference,
    CapabilityProfileSchemaVersion, CapabilityProfileTarget, CapabilityProfileTargetKind,
    StaticCapabilityProfile,
};
use pyvalue::PyStr;
use pyvalue::json::{Key as JsonKey, Value as Json};
use pyvalue::json_read::{Hooks, loads};

use crate::forge;
use crate::forge_l5fp_plan3::common::{self, Product};

/// `_pietto_ir_flat_differential.CONTROL` (`CORPUS[0]`, preserved).
const CONTROL: &str = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        id\n";

/// `_pietto_plan_differential.BOUND_SOURCE` (`CORPUS[1]`, bound).
const BOUND_SOURCE: &str = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    let added = id + 1\n    where added > 0\n    select:\n        added\n        flag = True\n        floating = 1.25\n        negative_zero = -0.0\n        text = \"https://example.invalid/0x/source/😀\"\n        large = 123456789012345678901234567890123456789012345678901234567890\n";

/// `construction(path, source, policy)`: the verified plan of the owner `result`.
fn construction(name: &str, source: &str, policy: P) -> Product {
    common::product(forge::roots(name, source), policy)
}

/// `portable.build_project_sql_plan_portable(verified)`.
fn portable(product: &Product) -> Arc<ProjectSQLPlanPortable> {
    build_project_sql_plan_portable(&product.roots.ast, &product.checked, None, None, None)
        .unwrap_or_else(|_| panic!("portable"))
}

/// `_change(document, record, name, value)`.
fn change(document: &Document, record: &Record, name: &str, value: Value) -> Document {
    let mut changed = record.clone();
    for field in &mut changed.fields {
        if field.name.as_str() == Some(name) {
            field.value = value.clone();
        }
    }
    let mut document = document.clone();
    for r in &mut document.records {
        if r.r#ref == record.r#ref {
            *r = changed.clone();
        }
    }
    document
}

/// A record's field value by name.
fn field<'r>(record: &'r Record, name: &str) -> &'r Value {
    let mut found = record
        .fields
        .iter()
        .filter(|f| f.name.as_str() == Some(name));
    &found.next().expect("field").value
}

/// `record.field(name).value.data == text`.
fn data_is(record: &Record, name: &str, text: &str) -> bool {
    matches!(&field(record, name).data, Data::Text(t) if t.as_str() == Some(text))
}

/// A JSON object's member.
fn member<'v>(value: &'v mut Json, name: &str) -> &'v mut Json {
    let Json::Object(pairs) = value else {
        panic!("an object")
    };
    let mut found = pairs.iter_mut().filter_map(|(key, v)| match key {
        JsonKey::Str(s) if s.as_str() == Some(name) => Some(v),
        _ => None,
    });
    found.next().expect("member")
}

/// tests/test_harness_plan_portability.py::test_field_roles_cycles_numeric_tags_and_foreign_bindings_reject
#[test]
fn test_field_roles_cycles_numeric_tags_and_foreign_bindings_reject() {
    let verified = construction("field_roles", BOUND_SOURCE, P::BindSafeLiterals);
    let product = portable(&verified);
    let parsed = parse_project_sql_plan_document(&product.canonical_bytes);
    let view = Inspection::new(&parsed).expect("inspection");
    let kind = |k: &str| view.for_kind(&PyStr::from(k)).expect("kind");
    let input_use = kind("project_sql_input_use")[0];
    let consumer = field(input_use, "consumer").clone();
    let generated = *(kind("project_sql_source_map_entry").iter())
        .find(|r| data_is(r, "nature", "generated_structure"))
        .expect("generated structure");
    let fixed = *(kind("project_sql_fixed_literal_value").iter())
        .find(|r| data_is(r, "tag", "Int"))
        .expect("an Int value");
    let plan = kind("project_sql_plan")[0];
    let changes = [
        (input_use, "producer", consumer),
        (
            generated,
            "nature",
            Value {
                tag: Tag::Enum,
                data: Data::Text(PyStr::from("syntax_correspondence")),
            },
        ),
        (
            fixed,
            "value",
            Value {
                tag: Tag::Boolean,
                data: Data::Bool(true),
            },
        ),
        (
            plan,
            "demands",
            Value {
                tag: Tag::Sequence,
                data: Data::Items(Vec::new()),
            },
        ),
    ];
    for (record, name, replacement) in changes {
        let outcome = evaluate_project_sql_plan_document(&change(
            &product.document,
            record,
            name,
            replacement,
        ));
        assert!(
            outcome.status != Status::Ok && outcome.canonical_bytes.is_none(),
            "{name}"
        );
    }
    let records = &product.document.records;
    let mut dup_last = records.clone();
    dup_last.push(records[records.len() - 1].clone());
    for mutation in [
        forge::drop_first(records),
        dup_last,
        forge::swapped(records, 1, 2),
    ] {
        let document = Document {
            records: mutation,
            ..(*product.document).clone()
        };
        assert!(evaluate_project_sql_plan_document(&document).status != Status::Ok);
    }
    let ast = &verified.roots.ast;
    let graft = Arc::new(graft!(
        product,
        bindings = forge::reversed(&product.bindings)
    ));
    let checked = verify_project_sql_plan_portable(ast, &graft, &verified.checked, None);
    assert!(!checked.expect("verification").verified());
    let foreign = construction("field_roles_foreign", BOUND_SOURCE, P::BindSafeLiterals);
    let checked = verify_project_sql_plan_portable(ast, &product, &foreign.checked, None);
    assert!(!checked.expect("verification").verified());
}

/// tests/test_harness_plan_portability.py::test_raw_refs_and_typed_document_resources_are_bounded
///
/// Adds the raw-read integer length bound (l5harness round 5, M4): a 6-digit ref position is
/// a resource limit, a 5-digit one is not.
#[test]
fn test_raw_refs_and_typed_document_resources_are_bounded() {
    let verified = construction("raw_refs", CONTROL, P::PreserveLiterals);
    let product = portable(&verified);
    let text = std::str::from_utf8(&product.canonical_bytes).expect("utf-8");
    let mut data = loads(&PyStr::from(text), &mut Hooks::default()).expect("json");
    let Json::Array(records) = member(&mut data, "records") else {
        panic!("records")
    };
    let Json::Array(r#ref) = member(&mut records[0], "ref") else {
        panic!("ref")
    };
    r#ref[1] = Json::Bool(true);
    assert_eq!(
        decode_project_sql_plan_mapping(&data).status,
        Status::InvalidRef
    );
    let raw = |position: &str| {
        text.replacen(
            "\"ref\":[\"observation\",0]",
            &format!("\"ref\":[\"observation\",{position}]"),
            1,
        )
    };
    let negative_zero = raw("-0");
    assert_ne!(negative_zero, text);
    let status = |raw: &str| parse_project_sql_plan_document(raw.as_bytes()).status;
    assert_eq!(status(&negative_zero), Status::InvalidValue);
    assert_eq!(status(&raw("100000")), Status::ResourceLimit);
    assert_ne!(status(&raw("10000")), Status::ResourceLimit);
    let oversized = Document {
        records: vec![product.document.records[0].clone(); MAX_RECORDS + 1],
        ..(*product.document).clone()
    };
    assert_eq!(
        evaluate_project_sql_plan_document(&oversized).status,
        Status::ResourceLimit
    );
    let rejected = Outcome {
        status: Status::InvalidDocument,
        document: None,
        canonical_bytes: None,
        record_position: None,
        field_position: None,
    };
    let refused = Inspection::new(&rejected).map(|_| ()).unwrap_err();
    assert!(forge::searches("checked document", refused));
}

/// A value of `tag` holding `data`.
fn value(tag: Tag, data: Data) -> Value {
    Value { tag, data }
}

/// `schema.Value(schema.Tag.SEQUENCE, ())`.
fn empty() -> Value {
    value(Tag::Sequence, Data::Items(Vec::new()))
}

/// `portable.verify_project_sql_plan_portable(graft, verified).issues`.
fn issues(
    ast: &pietto_ast::ast_nodes::Ast,
    graft: ProjectSQLPlanPortable,
    verified: &Product,
) -> Vec<RuntimeIssue> {
    let checked = verify_project_sql_plan_portable(ast, &Arc::new(graft), &verified.checked, None);
    checked.expect("verification").issues.clone()
}

/// tests/test_harness_plan_portability.py::test_minimal_normal_source_vertical_and_mandatory_terminal
///
/// The forbid half (`_encode_context` replaced by a failure) is recorded in `ported.tsv`.
#[test]
fn test_minimal_normal_source_vertical_and_mandatory_terminal() {
    let verified = construction("minimal_vertical", CONTROL, P::PreserveLiterals);
    let product = portable(&verified);
    let decoded = parse_project_sql_plan_document(&product.canonical_bytes);
    assert_eq!(decoded.status, Status::Ok);
    assert!(decoded.document.as_ref() == Some(&*product.document));
    assert!(decoded.canonical_bytes.as_ref() == Some(&product.canonical_bytes));
    let view = Inspection::new(&decoded).expect("inspection");
    let plan = view
        .for_kind(&PyStr::from("project_sql_plan"))
        .expect("kind")[0];
    assert_eq!(
        field(plan, "literal_policy"),
        &value(Tag::Enum, Data::Text(PyStr::from("preserve_literals")))
    );
    let Data::Items(exports) = &field(plan, "exports").data else {
        panic!("exports")
    };
    assert_eq!(exports.len(), 1);
    let Data::Ref(export_ref) = &exports[0].data else {
        panic!("a ref")
    };
    let export = view.record(export_ref).expect("record");
    assert_eq!(export.kind.as_str(), Some("project_sql_port"));
    let result_exports = view.for_kind(&PyStr::from("project_sql_result_export"));
    assert!(!result_exports.expect("kind").is_empty());
    let broken = change(&product.document, plan, "result_exports", empty());
    let rejection = evaluate_project_sql_plan_document(&broken);
    assert_eq!(rejection.status, Status::InvalidRelation);
    assert!(rejection.canonical_bytes.is_none());
    let checked =
        verify_project_sql_plan_portable(&verified.roots.ast, &product, &verified.checked, None);
    assert!(checked.expect("verification").verified());
}

/// `LET_ORDER`.
const LET_ORDER: &str = "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\nsource lhs: Row = postgres.table(\"lhs\")\nquery result:\n    let o:\n        from lhs\n        select:\n            id\n            key\n        order by:\n            id desc\n    from o\n    select:\n        id\n";

/// `OCCURRENCE_KINDS`.
const OCCURRENCE_KINDS: [&str; 2] = [
    "project_declaration_occurrence",
    "project_declaration_occurrence_identity",
];

/// tests/test_harness_plan_portability.py::test_a_relation_let_keeps_an_identity_apart_from_its_declaration
///
/// Python groups the records by content and reads `let_position` from each record's
/// original object; a Rust binding holds only the original's identity, so the record's own
/// `let_position` field stands for it (the encoder writes it from that object).
#[test]
fn test_a_relation_let_keeps_an_identity_apart_from_its_declaration() {
    let verified = construction("let_identity", LET_ORDER, forge::PRESERVE);
    let ast = &verified.roots.ast;
    let product = portable(&verified);
    let checked = verify_project_sql_plan_portable(ast, &product, &verified.checked, None);
    assert!(checked.expect("verification").verified());
    let absent = value(Tag::Absent, Data::None);
    let mut positions: Vec<Value> = (product.document.records.iter())
        .filter(|r| OCCURRENCE_KINDS.iter().any(|k| r.kind.as_str() == Some(k)))
        .map(|r| field(r, "let_position").clone())
        .collect();
    positions.dedup();
    positions.sort_by_key(|v| format!("{v:?}"));
    positions.dedup();
    let zero = value(Tag::Integer, Data::Text(PyStr::from("0")));
    let mut expected = vec![absent.clone(), zero];
    expected.sort_by_key(|v| format!("{v:?}"));
    assert_eq!(positions, expected);
    for kind in OCCURRENCE_KINDS {
        let mut merged = (*product.document).clone();
        for record in &mut merged.records {
            if record.kind.as_str() == Some(kind) {
                for f in &mut record.fields {
                    if f.name.as_str() == Some("let_position") {
                        f.value = absent.clone();
                    }
                }
            }
        }
        assert_eq!(
            evaluate_project_sql_plan_document(&merged).status,
            Status::InvalidRelation
        );
        let graft = graft!(product, document = Arc::new(merged));
        assert!(!_corresponds(ast, &graft).unwrap_or_else(|_| panic!("corresponds")));
        assert_eq!(
            issues(ast, graft, &verified),
            vec![RuntimeIssue::Correspondence]
        );
    }
}

/// tests/test_harness_plan_portability.py::test_typed_join_portability_requires_exact_authored_binding
///
/// `copy(clause)`: a copy of the clause node in a copy of the arena (a new identity).
#[test]
fn test_typed_join_portability_requires_exact_authored_binding() {
    let source = LET_ORDER
        .split("query result:")
        .next()
        .expect("head")
        .to_owned()
        + "source rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\nquery result:\n    from lhs\n    let r = rhs\n    inner join r on Link(lhs, r)\n    select:\n        id = lhs.id\n";
    let verified = construction("typed_join", &source, forge::PRESERVE);
    let product = portable(&verified);
    let ast = &verified.roots.ast;
    let checked = verify_project_sql_plan_portable(ast, &product, &verified.checked, None);
    assert!(checked.expect("verification").verified());
    let parsed = parse_project_sql_plan_document(&product.canonical_bytes);
    assert_eq!(parsed.status, Status::Ok);
    let entries = match &verified.roots.completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(c) => c.entries.clone(),
    };
    assert_eq!(entries.len(), 1);
    let clause = entries[0].r#use.clause;
    let key = Key::Node(clause.raw());
    assert_eq!(
        product.bindings.iter().filter(|(_, k)| *k == key).count(),
        1
    );
    let mut copied = (**ast).clone();
    let copy = copied.push(ast.get(clause).clone());
    let bindings = (product.bindings.iter())
        .map(|(r, k)| match *k == key {
            true => (r.clone(), Key::Node(copy.raw())),
            false => (r.clone(), k.clone()),
        })
        .collect();
    let graft = graft!(product, bindings = bindings);
    assert_eq!(
        issues(&copied, graft, &verified),
        vec![RuntimeIssue::Correspondence]
    );
}

/// tests/test_harness_plan_portability.py::test_coherent_document_is_not_runtime_authentication
#[test]
fn test_coherent_document_is_not_runtime_authentication() {
    let verified = construction("coherent", CONTROL, P::PreserveLiterals);
    let product = portable(&verified);
    let symbol = (product.document.records.iter())
        .find(|r| r.kind.as_str() == Some("project_sql_symbol"))
        .expect("symbol");
    let label = value(
        Tag::Text,
        Data::Text(PyStr::from("different_authored_label")),
    );
    let different = change(&product.document, symbol, "label", label);
    let outcome = evaluate_project_sql_plan_document(&different);
    assert_eq!(outcome.status, Status::Ok);
    let graft = graft!(
        product,
        document = Arc::new(different),
        canonical_bytes = outcome.canonical_bytes.expect("bytes")
    );
    assert_eq!(
        issues(&verified.roots.ast, graft, &verified),
        vec![RuntimeIssue::Correspondence]
    );
}

/// tests/test_harness_plan_portability.py::test_bound_literals_preserve_typed_values_and_complete_uses
#[test]
fn test_bound_literals_preserve_typed_values_and_complete_uses() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let verified = construction("bound_values", BOUND_SOURCE, P::BindSafeLiterals);
    let product = portable(&verified);
    let checked =
        verify_project_sql_plan_portable(&verified.roots.ast, &product, &verified.checked, None);
    assert!(checked.expect("verification").verified());
    let parsed = parse_project_sql_plan_document(&product.canonical_bytes);
    let view = Inspection::new(&parsed).expect("inspection");
    let kind = |k: &str| view.for_kind(&PyStr::from(k)).expect("kind");
    let values: Vec<Value> = (kind("project_sql_fixed_literal_value").iter())
        .map(|r| field(r, "value").clone())
        .collect();
    let text = |t: &str| Data::Text(PyStr::from(t));
    assert!(values.contains(&value(Tag::Boolean, Data::Bool(true))));
    assert!(values.contains(&value(Tag::Float, text("0x1.4000000000000p+0"))));
    assert!(values.contains(&value(Tag::Float, text("0x0.0p+0"))));
    assert!(values.contains(&value(
        Tag::Text,
        text("https://example.invalid/0x/source/😀")
    )));
    assert!(values.iter().any(|v| v.tag == Tag::Integer
        && matches!(&v.data, Data::Text(t) if t.as_str().is_some_and(|s| s.len() > 50))));
    assert!(!kind("project_sql_unary").is_empty());
    let plan = kind("project_sql_plan")[0];
    for name in ["literal_slots", "bind_uses"] {
        let outcome =
            evaluate_project_sql_plan_document(&change(&product.document, plan, name, empty()));
        assert!(
            outcome.status != Status::Ok && outcome.canonical_bytes.is_none(),
            "{name}"
        );
    }
    let envelope = kind("project_sql_fixed_envelope")[0];
    let outcome =
        evaluate_project_sql_plan_document(&change(&product.document, envelope, "values", empty()));
    assert!(outcome.status != Status::Ok);
}

/// `_pietto_plan_differential.SET_SOURCE` (`CORPUS[2]`, preserved).
const SET_SOURCE: &str = "shape Row:\n    id: Decimal(10, 2) | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\ntable visible:\n    from lhs\n    select distinct:\n        id\n    order by:\n        id\n    limit 2\ntable combined:\n    union all visible, rhs, visible\nquery result:\n    except distinct combined, visible\n";

/// `_pietto_ir_flat_differential.FD_SOURCE` (`CORPUS[4]`, preserved).
const FD_SOURCE: &str = "shape Row:\n    value: Int\n    hidden: Float | None\n    by_value = unique(value)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select distinct:\n        value\n    order by:\n        hidden\n";

/// `_pietto_plan_aggregate._ordinary(body)`.
fn ordinary(body: &str) -> String {
    format!(
        "shape Row:\n    id: Int\n    value: Int | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n{body}"
    )
}

/// A checked portable product: verified, parsed back equal, and its inspection.
fn checked_view(verified: &Product) -> (Arc<ProjectSQLPlanPortable>, Inspection) {
    let product = portable(verified);
    let checked =
        verify_project_sql_plan_portable(&verified.roots.ast, &product, &verified.checked, None);
    assert!(checked.expect("verification").verified());
    let outcome = parse_project_sql_plan_document(&product.canonical_bytes);
    assert_eq!(outcome.status, Status::Ok);
    assert!(outcome.canonical_bytes.as_ref() == Some(&product.canonical_bytes));
    let view = Inspection::new(&outcome).expect("inspection");
    (product, view)
}

/// `evaluate(_change(document, record, name, value))` is refused and has no bytes.
fn refused(document: &Document, record: &Record, name: &str, value: Value) -> bool {
    let outcome = evaluate_project_sql_plan_document(&change(document, record, name, value));
    outcome.status != Status::Ok && outcome.canonical_bytes.is_none()
}

/// tests/test_harness_plan_portability.py::test_set_decimal_and_both_order_proofs
#[test]
fn test_set_decimal_and_both_order_proofs() {
    for case in [2, 4] {
        let source = if case == 2 { SET_SOURCE } else { FD_SOURCE };
        let verified = construction("set_decimal", source, P::PreserveLiterals);
        let (product, view) = checked_view(&verified);
        let kind = |k: &str| view.for_kind(&PyStr::from(k)).expect("kind");
        let mut mutations: Vec<(&Record, &str, Value)> = Vec::new();
        if case == 2 {
            let bodies = kind("project_sql_set_body");
            let kinds: Vec<_> = bodies
                .iter()
                .map(|r| field(r, "kind").data.clone())
                .collect();
            let text = |t: &str| Data::Text(PyStr::from(t));
            assert_eq!(kinds, [text("union"), text("except")]);
            assert!(!kind("decimal_precision_scale").is_empty());
            let parented = *(kind("project_row_equivalence_field").iter())
                .find(|r| matches!(&field(r, "parents").data, Data::Items(i) if !i.is_empty()))
                .expect("a parented field");
            mutations.push((bodies[bodies.len() - 1], "operands", empty()));
            mutations.push((parented, "parents", empty()));
            for column in kind("project_sql_set_column") {
                mutations.push((column, "inputs", empty()));
            }
        } else {
            let hidden = kind("project_sql_hidden_order_requirement")[0];
            let closure = kind("project_ir_output_strict_closure")[0];
            assert!(!kind("project_ir_output_fd_proof_step").is_empty());
            mutations.push((hidden, "proof", value(Tag::Absent, Data::None)));
            mutations.push((closure, "witness", empty()));
        }
        for (record, name, replacement) in mutations {
            assert!(
                refused(&product.document, record, name, replacement),
                "{case} {name}"
            );
        }
    }
}

/// tests/test_harness_plan_portability.py::test_aggregate_composition_preserves_real_leaf_facts_in_portable_plan
#[test]
fn test_aggregate_composition_preserves_real_leaf_facts_in_portable_plan() {
    for joined in [false, true] {
        let source = if joined {
            "shape Row:\n    id: Int\n    key: Int | None\n    row_key = unique(id)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nquery result:\n    from lhs\n    let r = rhs\n    left join r on lhs.id == r.id\n    group by:\n        lhs.id\n    select:\n        combined = coalesce(sum(r.key) + sum(r.key), 0) + lhs.id\n        row_count = count()\n".to_owned()
        } else {
            ordinary("    select:\n        total = coalesce(sum(value) + sum(value), 0)\n")
        };
        let verified = construction("aggregate_composition", &source, forge::PRESERVE);
        let (product, view) = checked_view(&verified);
        let kind = |k: &str| view.for_kind(&PyStr::from(k)).expect("kind");
        assert_eq!(kind("project_aggregate_leaf_fact").len(), 2);
        let compositions = kind("project_aggregate_composition_result_fact");
        assert_eq!(compositions.len(), 1);
        let composition = compositions[0];
        let Data::Items(leaves) = &field(composition, "leaves").data else {
            panic!("leaves")
        };
        for changed in [leaves[..1].to_vec(), forge::reversed(leaves)] {
            let forged = change(
                &product.document,
                composition,
                "leaves",
                value(Tag::Sequence, Data::Items(changed)),
            );
            assert!(evaluate_project_sql_plan_document(&forged).status != Status::Ok);
        }
        if joined {
            let output = kind("project_joined_composition_output_occurrence")[0];
            let mapping = value(Tag::Mapping, Data::Items(Vec::new()));
            let forged = change(&product.document, output, "composition_group_keys", mapping);
            assert!(evaluate_project_sql_plan_document(&forged).status != Status::Ok);
        }
    }
}

/// tests/test_harness_plan_portability.py::test_grouped_zero_leaf_composition_cannot_be_reclassified_global
#[test]
fn test_grouped_zero_leaf_composition_cannot_be_reclassified_global() {
    let source = ordinary(
        "    group by:\n        id\n    select:\n        fixed = 7\n        count_rows = count()\n",
    );
    let verified = construction("zero_leaf", &source, forge::PRESERVE);
    let product = portable(&verified);
    let decoded = parse_project_sql_plan_document(&product.canonical_bytes);
    assert_eq!(decoded.status, Status::Ok);
    let view = Inspection::new(&decoded).expect("inspection");
    let kind = PyStr::from("project_aggregate_composition_result_fact");
    let composition = view.for_kind(&kind).expect("kind")[0];
    let forged = change(
        &product.document,
        composition,
        "grouped",
        value(Tag::Boolean, Data::Bool(false)),
    );
    assert!(evaluate_project_sql_plan_document(&forged).status != Status::Ok);
}

/// tests/test_harness_plan_portability.py::test_seven_join_kinds_preserve_pre_match_and_output_roles
#[test]
fn test_seven_join_kinds_preserve_pre_match_and_output_roles() {
    for kind in ["inner", "left", "cross", "right", "full"] {
        let on = if kind == "cross" { "" } else { " on True" };
        let source = common::join_source("lhs.id == r.id").replace(
            "    inner join r on lhs.id == r.id\n",
            &format!("    {kind} join r{on}\n"),
        );
        let verified = construction("seven_joins", &source, forge::PRESERVE);
        let (product, view) = checked_view(&verified);
        let kind_of = |k: &str| view.for_kind(&PyStr::from(k)).expect("kind");
        let join = kind_of("project_sql_join")[0];
        let wrong = change(&product.document, join, "inputs", empty());
        assert!(
            evaluate_project_sql_plan_document(&wrong).status != Status::Ok,
            "{kind}"
        );
        assert_eq!(
            kind_of("project_sql_join_port").len(),
            verified.plan.join_ports.len()
        );
    }
}

/// The record `product.bindings` names for the object of `key`.
fn bound_record<'d>(product: &'d ProjectSQLPlanPortable, key: &Key) -> &'d Record {
    let refs: Vec<_> = product.bindings.iter().filter(|(_, k)| k == key).collect();
    let [(r#ref, _)] = &refs[..] else {
        panic!("one binding of {key:?}: {}", refs.len())
    };
    (product.document.records.iter())
        .find(|record| record.r#ref == *r#ref)
        .expect("a record")
}

/// The identity key of a plan record (`Obj::Rec`).
fn rec_key<T: Portable>(record: &Arc<T>) -> Key {
    Key::Rec(Arc::as_ptr(record).cast::<()>() as usize, record.type_key())
}

/// tests/test_harness_plan_portability.py::test_bound_predicate_literals_keep_normalized_context_paths
#[test]
fn test_bound_predicate_literals_keep_normalized_context_paths() {
    for joined in [false, true] {
        let target = if joined { "rhs" } else { "lhs" };
        let join = match joined {
            true => "    inner join rhs on Same(lhs, rhs) and rhs.id > 0\n",
            false => "",
        };
        let source = format!(
            "shape Row:\n    id: Int\n    row_key = unique(id)\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Same(a: Row, b: Row):\n    a.id == b.id\nquery result:\n    from lhs\n{join}    let keep = Same(lhs, {target}) and lhs.id > 1\n    where Same(lhs, {target}) and lhs.id > 2\n    select:\n        id = lhs.id\n        flag = Same(lhs, {target}) and lhs.id > 3\n        earlier = keep\n"
        );
        let verified = construction("bound_predicate", &source, P::BindSafeLiterals);
        let ast = &verified.roots.ast;
        let product = portable(&verified);
        let checked = verify_project_sql_plan_portable(ast, &product, &verified.checked, None);
        assert!(checked.expect("verification").verified());
        let parsed = parse_project_sql_plan_document(&product.canonical_bytes);
        assert_eq!(parsed.status, Status::Ok);
        let plan = &verified.plan;
        let positions: Vec<_> = plan
            .literal_slots
            .iter()
            .map(|s| s.site.position.clone())
            .collect();
        let mut expected = vec!["let", "where", "select"];
        if joined {
            expected.push("on");
        }
        let roles: std::collections::BTreeSet<_> =
            positions.iter().map(|p| p.role.value()).collect();
        assert_eq!(roles, expected.iter().copied().collect(), "{joined}");
        assert_eq!(positions.len(), expected.len());
        let predicate_of = |position: &Arc<ProjectSQLLiteralPosition>| {
            let ProjectSQLLiteralContext::ProjectSQLSite(site) = &position.context else {
                panic!("a site context")
            };
            predicate_expression(site)
                .expect("predicate")
                .expect("a predicate")
        };
        for position in &positions {
            let predicate = predicate_of(position);
            assert!(predicate.parent.is_none());
            let (Expr::BinaryExpr(authored), Expr::BinaryExpr(expression)) =
                (predicate.authored, predicate.expression)
            else {
                panic!("binary predicates")
            };
            assert_ne!(authored, expression);
            let right = ast.get(expression).right;
            assert_eq!(right, ast.get(authored).right);
            let parents: Vec<_> = position
                .ancestry
                .iter()
                .map(|(parent, _)| *parent)
                .collect();
            assert_eq!(parents, [predicate.expression, right]);
            let demands: Vec<_> = (plan.demands.iter())
                .filter_map(|demand| match demand {
                    ProjectSQLDemand::ProjectSQLLiteralDemand(d)
                        if Arc::ptr_eq(&d.r#use.slot.site.position, position) =>
                    {
                        Some(d.clone())
                    }
                    _ => None,
                })
                .collect();
            let [demand] = &demands[..] else {
                panic!("one literal demand")
            };
            let contexts: Vec<_> = demand.contexts.iter().map(|c| c.expression).collect();
            assert_eq!(
                contexts,
                [
                    predicate.expression,
                    right,
                    Expr::LiteralExpr(position.literal)
                ]
            );
            let position_record = bound_record(&product, &rec_key(position));
            let ancestry = field(position_record, "ancestry");
            let Data::Items(items) = &ancestry.data else {
                panic!("an ancestry sequence")
            };
            let (first, second) = (&items[0], &items[1]);
            let Data::Items(pair) = &first.data else {
                panic!("an ancestry pair")
            };
            let reference = |key: Key| {
                value(
                    Tag::Ref,
                    Data::Ref(bound_record(&product, &key).r#ref.clone()),
                )
            };
            let authored_ref = reference(Key::Node(authored.raw()));
            let other: Vec<_> = (positions.iter())
                .filter(|o| {
                    let wanted = if position.role.value() != "where" {
                        "where"
                    } else {
                        "select"
                    };
                    o.role.value() == wanted
                })
                .collect();
            let [other] = &other[..] else {
                panic!("one other position")
            };
            let foreign = reference(Key::Node(predicate_of(other).expression.raw()));
            let sequence = |items: Vec<Value>| value(Tag::Sequence, Data::Items(items));
            let zero = value(Tag::Integer, Data::Text(PyStr::from("0")));
            for (damage, replacement) in [
                (
                    "authored_root",
                    sequence(vec![
                        sequence(vec![authored_ref, pair[1].clone()]),
                        second.clone(),
                    ]),
                ),
                (
                    "other_context",
                    sequence(vec![
                        sequence(vec![foreign, pair[1].clone()]),
                        second.clone(),
                    ]),
                ),
                ("shortened", sequence(vec![second.clone()])),
                (
                    "wrong_operand",
                    sequence(vec![sequence(vec![pair[0].clone(), zero]), second.clone()]),
                ),
            ] {
                let changed = change(&product.document, position_record, "ancestry", replacement);
                let status = evaluate_project_sql_plan_document(&changed).status;
                assert_eq!(status, Status::InvalidRelation, "{damage}");
            }
            let demand_record = bound_record(&product, &rec_key(demand));
            let Data::Items(contexts) = &field(demand_record, "contexts").data else {
                panic!("a contexts sequence")
            };
            for replacement in [
                sequence(contexts[1..].to_vec()),
                sequence(contexts.iter().rev().cloned().collect()),
            ] {
                let changed = change(&product.document, demand_record, "contexts", replacement);
                let status = evaluate_project_sql_plan_document(&changed).status;
                assert_eq!(status, Status::InvalidRelation);
            }
            let owner = reference(rec_key(&plan.sources[0].source.owner()));
            let changed = change(&product.document, position_record, "owner", owner);
            let status = evaluate_project_sql_plan_document(&changed).status;
            assert_eq!(status, Status::InvalidRelation);
        }
    }
}

/// `_pietto_plan_differential.STAGED_SOURCE` (`CORPUS[3]`, preserved).
const STAGED_SOURCE: &str = "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    group by:\n        id\n    select:\n        total = count()\n        w = rank() window(order by total)\n    having:\n        total > 0\n    qualify:\n        w <= 3\n    order by:\n        total\n    limit 2\n";

/// `_pietto_plan_differential.assessment(verified)` (mode `partial`: a PostgreSQL 18 base
/// profile with no fact).
fn assessment(verified: &Product) -> Arc<ProjectSQLTargetAssessmentVerification> {
    let kind = CapabilityProfileTargetKind::Database;
    let database = CapabilityProfileTarget::new(kind, "postgresql", "18", None, None);
    let database = Arc::new(database.expect("database"));
    let identity = CapabilityProfileIdentity::new("phase65", "portable-probe").expect("id");
    let reference = CapabilityProfileReference::new(Arc::new(identity), "profile-1");
    let profile = StaticCapabilityProfile::new(
        CapabilityProfileSchemaVersion::ProfileV1,
        Arc::new(reference.expect("reference")),
        database.clone(),
        CapabilityProfileKind::Base,
        vec![],
        vec![],
    );
    let profile = Arc::new(profile.expect("profile"));
    let request = prepare_project_sql_target_request(Some(&database), Some(&profile), &[], None);
    let request = request.expect("request");
    let ast = &verified.roots.ast;
    let product = build_project_sql_target_assessment(ast, &verified.checked, &request, None);
    let product = product.expect("assessment");
    let checked = verify_project_sql_target_assessment(ast, &product, &verified.checked, &request);
    let checked = checked.expect("verification");
    assert!(checked.verified());
    checked
}

/// tests/test_harness_plan_portability.py::test_group_window_qualify_and_explicit_target_vertical
#[test]
fn test_group_window_qualify_and_explicit_target_vertical() {
    let verified = construction("staged", STAGED_SOURCE, P::PreserveLiterals);
    let ast = &verified.roots.ast;
    let supplied = assessment(&verified);
    let product =
        build_project_sql_plan_portable(ast, &verified.checked, None, None, Some(&supplied));
    let product = product.unwrap_or_else(|_| panic!("portable"));
    let checked =
        verify_project_sql_plan_portable(ast, &product, &verified.checked, Some(&supplied));
    assert!(checked.expect("verification").verified());
    let without = verify_project_sql_plan_portable(ast, &product, &verified.checked, None);
    assert!(!without.expect("verification").verified());
    let parsed = parse_project_sql_plan_document(&product.canonical_bytes);
    let view = Inspection::new(&parsed).expect("inspection");
    let kind = |k: &str| view.for_kind(&PyStr::from(k)).expect("kind");
    for k in [
        "project_sql_aggregation",
        "project_sql_window",
        "project_sql_qualify_site",
        "project_sql_target_aspect",
    ] {
        assert!(!kind(k).is_empty(), "{k}");
    }
    for (k, name) in [
        ("project_sql_plan", "windows"),
        ("project_sql_target_assessment", "demands"),
        ("project_sql_target_demand", "aspects"),
        ("project_sql_target_summary", "pending_realizations"),
    ] {
        let record = kind(k)[0];
        let changed = change(&product.document, record, name, empty());
        let rejected = evaluate_project_sql_plan_document(&changed);
        assert!(
            rejected.status != Status::Ok && rejected.canonical_bytes.is_none(),
            "{k}.{name}"
        );
    }
}

/// `semantic.capability_providers.canonical_capability_provider_inputs` (counted).
const PROVIDER: &str = "semantic.capability_providers.canonical_capability_provider_inputs";

/// tests/test_harness_plan_portability.py::test_explicit_raw_target_evidence_and_applicability
///
/// The provider forbid: `canonical_capability_provider_inputs` (counted under the dev-only
/// feature `forge-counters`) gains no call while the portable product is built and verified.
#[test]
fn test_explicit_raw_target_evidence_and_applicability() {
    use crate::forge_l5fp_plan3::test_plan_target_profiles::{
        database, declared, prepare, profile, real_facts,
    };
    let verified = construction("explicit_raw_target", CONTROL, P::PreserveLiterals);
    let ast = &verified.roots.ast;
    let target = database("postgresql", "18");
    let real = real_facts();
    let negative = CapabilityFact::new(
        real[0].key.clone(),
        CapabilitySupport::ExplicitlyUnsupported,
        real[0].disposition.clone(),
        real[0].evidence.clone(),
    );
    let negative = Arc::new(negative.expect("negative"));
    for mode in [
        "none", "positive", "negative", "conflict", "mismatch", "blocked",
    ] {
        let facts = match mode {
            "negative" => vec![negative.clone()],
            "conflict" => [&real[..], std::slice::from_ref(&negative)].concat(),
            _ => real.clone(),
        };
        let base = match mode {
            "mismatch" => declared(&database("postgresql", "17"), &facts),
            _ => declared(&target, &facts),
        };
        let overlays = match mode {
            "blocked" => vec![profile(
                &database("mysql", "8.4"),
                &[],
                "wrong",
                Some(&base),
                "1",
            )],
            _ => vec![],
        };
        let request = match mode {
            "none" => prepare_project_sql_target_request(None, None, &[], None).expect("request"),
            _ => prepare(&target, Some(&base), &overlays),
        };
        let built = build_project_sql_target_assessment(ast, &verified.checked, &request, None);
        let built = built.expect("assessment");
        let supplied =
            verify_project_sql_target_assessment(ast, &built, &verified.checked, &request);
        let supplied = supplied.expect("assessment verification");
        let before = calls();
        assert!(
            mode == "none" || before.contains_key(PROVIDER),
            "{mode}: the counter sees acquisition"
        );
        let product =
            build_project_sql_plan_portable(ast, &verified.checked, None, None, Some(&supplied))
                .unwrap_or_else(|_| panic!("{mode}: portable"));
        let checked =
            verify_project_sql_plan_portable(ast, &product, &verified.checked, Some(&supplied));
        assert!(checked.expect("portable verification").verified(), "{mode}");
        assert_eq!(
            calls().get(PROVIDER),
            before.get(PROVIDER),
            "{mode}: Portable path reacquired a provider"
        );
        let parsed = parse_project_sql_plan_document(&product.canonical_bytes);
        let view = Inspection::new(&parsed).expect("inspection");
        let summary = view.for_kind(&PyStr::from("project_sql_target_summary"));
        let summary = summary.expect("kind")[0];
        let posture = value(
            Tag::Enum,
            Data::Text(PyStr::from("complete_requirements_satisfied")),
        );
        let false_support = change(&product.document, summary, "posture", posture);
        let status = evaluate_project_sql_plan_document(&false_support).status;
        assert!(status != Status::Ok, "{mode}");
    }
}

/// tests/test_harness_plan_portability.py::test_supplied_catalog_remains_an_unmapped_residual
#[test]
fn test_supplied_catalog_remains_an_unmapped_residual() {
    use crate::forge_l5fp_plan3::test_plan_target_profiles::{
        database, declared, real_facts, selected_context,
    };
    let verified = construction("supplied_catalog", CONTROL, P::PreserveLiterals);
    let ast = &verified.roots.ast;
    let target = database("postgresql", "18");
    let base = declared(&target, &real_facts());
    let context = selected_context("18");
    let request =
        prepare_project_sql_target_request(Some(&target), Some(&base), &[], Some(&context));
    let request = request.expect("request");
    let built = build_project_sql_target_assessment(ast, &verified.checked, &request, None);
    let built = built.expect("assessment");
    let supplied = verify_project_sql_target_assessment(ast, &built, &verified.checked, &request);
    let supplied = supplied.expect("assessment verification");
    let product =
        build_project_sql_plan_portable(ast, &verified.checked, None, None, Some(&supplied))
            .unwrap_or_else(|_| panic!("portable"));
    let parsed = parse_project_sql_plan_document(&product.canonical_bytes);
    let view = Inspection::new(&parsed).expect("inspection");
    let kind = |k: &str| view.for_kind(&PyStr::from(k)).expect("kind");
    assert!(!kind("target_catalog_residual").is_empty());
    let record = kind("project_sql_target_request")[0];
    let missing = change(&product.document, record, "catalog_residuals", empty());
    assert!(evaluate_project_sql_plan_document(&missing).status != Status::Ok);
}

/// tests/test_harness_plan_portability.py::test_runtime_accessors_and_original_products_survive_disabled_encoding
///
/// The encoder forbid is the in-crate half (`src/_project/forge_tests_l5fp_plan3.rs`).
#[test]
fn test_runtime_accessors_and_original_products_survive_disabled_encoding() {
    let verified = construction("runtime_accessors", CONTROL, P::PreserveLiterals);
    let ast = &verified.roots.ast;
    let view = &verified.view;
    let requirements = view.requirements(ast).expect("requirements");
    let source_map = view.source_map(ast).expect("source map");
    let supplied = assessment(&verified);
    let assessed = inspect_project_sql_target_assessment(ast, &supplied).expect("assessed");
    for product in [
        view.portable(ast, None),
        requirements.portable(ast),
        source_map.portable(ast),
        assessed.portable(ast),
    ] {
        let product = product.unwrap_or_else(|_| panic!("portable"));
        let parsed = parse_project_sql_plan_document(&product.canonical_bytes);
        assert!(parsed.status == Status::Ok);
    }
    let combined = build_project_sql_plan_portable(
        ast,
        &verified.checked,
        Some(&requirements.verification),
        Some(&source_map.verification),
        Some(&supplied),
    )
    .unwrap_or_else(|_| panic!("combined"));
    let checked =
        verify_project_sql_plan_portable(ast, &combined, &verified.checked, Some(&supplied));
    assert!(checked.expect("portable verification").verified());
    assert!(
        !view
            .requirements(ast)
            .expect("requirements")
            .entries()
            .is_empty()
    );
    assert!(!(view.source_map(ast).expect("map").source_map.entries).is_empty());
    assert!(!requirements.entries().is_empty() && !source_map.source_map.links.is_empty());
    assert!(!assessed.assessment.demands.is_empty());
    let envelope = verified.checked.envelope.as_deref().expect("an envelope");
    let stale = graft_arc!(
        verified.checked,
        envelope = Some(Arc::new(graft!(envelope)))
    );
    let raised = build_project_sql_plan_portable(ast, &stale, None, None, None);
    assert!(matches!(raised, Err(PortableRaise::Transport(_))));
}

/// `_pietto_plan_results._source(body, type_name=..., kind=...)`.
fn results_source(body: &str, type_name: &str, kind: &str) -> String {
    format!(
        "shape Row:\n    value: {type_name} | None\n    hidden: Float | None\nsource rows: Row = postgres.table(\"rows\")\n{kind} result:\n    from rows\n{body}"
    )
}

/// The head of `_pietto_project_join._source` (shapes, sources, relationship).
fn join_head(predicate: &str) -> String {
    let source = common::join_source(predicate);
    source
        .split("query result:")
        .next()
        .expect("head")
        .to_owned()
}

/// tests/test_harness_plan_portability.py::test_proof_premises_and_shared_imported_nominal_identity
#[test]
fn test_proof_premises_and_shared_imported_nominal_identity() {
    for case in ["right_limit", "right_global", "shared", "alias", "imports"] {
        let name = format!("proof_premises_{case}");
        let roots = match case {
            "right_limit" => {
                let source = join_head("True")
                    + "table right_named:\n    from rhs\n    select:\n        id\n    order by id\n    limit 1\nquery result:\n    from lhs\n    let r = right_named\n    inner join r on True\n    select:\n        id = lhs.id\n";
                forge::joined_roots(&name, &source)
            }
            "right_global" => {
                let tail = (common::join_source("lhs.id == r.id"))
                    .replace("query result:", "table upstream:")
                    .replace("id = lhs.id", "total = count()");
                let source = tail
                    + "query result:\n    from lhs\n    let r = upstream\n    inner join r on True\n    select:\n        id = lhs.id\n";
                let last =
                    |_: &_, c: &_| forge::requests(c).into_iter().last().into_iter().collect();
                forge::many_requests(&name, &[&source], &last).remove(0)
            }
            "shared" => forge::roots(
                &name,
                &crate::forge_l5fp_plan3::test_plan_target_profiles::repeated_sets(12),
            ),
            "alias" => {
                let typed =
                    results_source("    select distinct:\n        value\n", "Alias", "query")
                        .replace("query result:", "table typed:");
                let source = "type Base = Decimal(10, 2)\ntype Alias = Base\n".to_owned()
                    + &typed
                    + "query result:\n    from typed\n    select distinct:\n        value\n";
                forge::roots(&name, &source)
            }
            _ => {
                let producer = results_source(
                    "    select distinct:\n        value\n    order by:\n        value\n    limit 1\n",
                    "Int",
                    "table",
                )
                .replace("table result:", "table capped:")
                    + "export table capped\n";
                let facade =
                    "from \"producer.pietto\" import table capped as public\nexport table public\n";
                let source = "from \"facade.pietto\" import table public as chosen\nquery result:\n    from chosen\n    let again = chosen\n    cross join again\n    select distinct:\n        first = chosen.value\n        second = again.value\n    order by:\n        chosen.value\n    limit 0\n";
                let files = [
                    ("producer.pietto", producer.as_str()),
                    ("facade.pietto", facade),
                    ("main.pietto", source),
                ];
                forge::roots_files(&name, &files)
            }
        };
        let verified = common::product(roots, P::BindSafeLiterals);
        let ast = &verified.roots.ast;
        let product = portable(&verified);
        let checked = verify_project_sql_plan_portable(ast, &product, &verified.checked, None);
        assert!(checked.expect("portable verification").verified(), "{case}");
        let parsed = parse_project_sql_plan_document(&product.canonical_bytes);
        let view = Inspection::new(&parsed).expect("inspection");
        let kind = |k: &str| view.for_kind(&PyStr::from(k)).expect("kind");
        if case.starts_with("right_") {
            let proof = kind("project_ir_single_match_proof_image")[0];
            assert!(
                matches!(&field(proof, "premise_nodes").data, Data::Items(items) if !items.is_empty()),
                "{case}"
            );
            assert!(!verified.plan.single_match_proofs.is_empty(), "{case}");
            let missing = change(&product.document, proof, "premise_nodes", empty());
            let status = evaluate_project_sql_plan_document(&missing).status;
            assert!(status != Status::Ok, "{case}");
        }
        if case == "shared" {
            assert_eq!(kind("project_sql_definition").len(), 15);
            assert_eq!(kind("project_sql_input_use").len(), 26);
        }
        if case == "imports" {
            assert!(!kind("project_module_access_hop").is_empty());
            let item = kind("project_sql_order_item")[0];
            let determination = field(item, "determination");
            let Data::Items(parts) = &determination.data else {
                panic!("a tuple determination")
            };
            // Missing visible evidence cannot be excused by a nonempty target tuple.
            let broken = Value {
                tag: determination.tag,
                data: Data::Items(vec![parts[0].clone(), empty(), parts[2].clone()]),
            };
            let changed = change(&product.document, item, "determination", broken);
            let status = evaluate_project_sql_plan_document(&changed).status;
            assert!(status != Status::Ok, "{case}");
        }
    }
}
