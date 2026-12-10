//! `tests/test_harness_ir_differential.py` (base `c32efdd`): each forge edits the portable pure
//! document of a verified inspection product and asserts the pure evaluator refuses it (no
//! canonical bytes). Sources: `cases-harness.tsv` (`harness_*`). JSON fields are edited with
//! `pyvalue::json` (Python's `json.loads`/`json.dumps` defaults).

use pietto_observe::_project::project_query_block_ir_pure_boundary::{
    PROJECT_QUERY_BLOCK_IR_PURE_ABSENT as ABSENT, ProjectQueryBlockIRPortableRef as Ref,
    ProjectQueryBlockIRPureDocument as Document, ProjectQueryBlockIRPureRecord as Record,
    ProjectQueryBlockIRPureStatus as Pure, ProjectQueryBlockIRPureValue as Value,
    ProjectQueryBlockIRRecordKind as K, evaluate_project_query_block_ir_document as evaluate,
    project_query_block_ir_pure_enumeration as enumeration,
    project_query_block_ir_pure_integers as integers, project_query_block_ir_pure_ref as pure_ref,
    project_query_block_ir_pure_refs as refs, project_query_block_ir_pure_text as text,
    project_query_block_ir_pure_texts as texts,
};
use pietto_qbir::_project::project_query_block_ir_inspection::build_project_query_block_ir_inspection;
use pyvalue::json::{DumpsOptions, Key, Value as Json, dumps};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

use super::common::{request, roots_case, source, with_requests};
use crate::forge::{Roots, roots_main};

/// `_document(tmp_path, source)`: the verified inspection product's pure document.
fn document(roots: &Roots) -> Document {
    let product = build_project_query_block_ir_inspection(&roots.bundle(), &roots.ast);
    (*product.expect("inspection").document).clone()
}

/// `_value(record, key)`.
fn value<'a>(record: &'a Record, key: &str) -> &'a Value {
    let found = record.fields.iter().find(|f| f.key.as_str() == Some(key));
    &found.unwrap_or_else(|| panic!("{key}")).value
}

/// `_field(record, key, value)`.
fn field(record: &Record, key: &str, value: Value) -> Record {
    let mut record = record.clone();
    for item in &mut record.fields {
        if item.key.as_str() == Some(key) {
            item.value = value.clone();
        }
    }
    record
}

/// The records of `document` of one kind.
fn of(document: &Document, kind: K) -> Vec<Record> {
    document
        .records
        .iter()
        .filter(|r| r.kind == kind)
        .cloned()
        .collect()
}

/// `replace(document, records=...)` is refused: not OK and no canonical bytes.
fn assert_refused(document: &Document, records: Vec<Record>) {
    let changed = Document {
        records,
        ..document.clone()
    };
    let outcome = evaluate(&changed);
    assert_ne!(outcome.status, Pure::Ok);
    assert!(outcome.canonical_bytes.is_none());
}

/// `document.records` with every record equal to a changed one's original replaced (`r is old`:
/// each record of a document is a distinct value, and the tests pick one by position).
fn substituted(document: &Document, changes: &[(usize, Record)]) -> Vec<Record> {
    (document.records.iter().enumerate())
        .map(|(i, r)| match changes.iter().find(|(at, _)| *at == i) {
            Some((_, new)) => new.clone(),
            None => r.clone(),
        })
        .collect()
}

/// The position of `record` in `document` (the first equal record).
fn at(document: &Document, record: &Record) -> usize {
    document
        .records
        .iter()
        .position(|r| r == record)
        .expect("record")
}

/// `_json_record(record, key)`.
fn json_of(record: &Record, key: &str) -> Json {
    let text = value(record, key).text.clone().expect("text");
    loads(&text, &mut Hooks::default()).expect("json")
}

/// `pure_text(json.dumps(data))`.
fn json_text(data: &Json) -> Value {
    text(dumps(data, &DumpsOptions::default()).expect("dumps"))
}

/// `data[key]` of a JSON object (inserted when missing).
fn member<'a>(data: &'a mut Json, key: &str) -> &'a mut Json {
    let Json::Object(items) = data else {
        panic!("an object")
    };
    let position = items
        .iter()
        .position(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)));
    let position = position.unwrap_or_else(|| {
        items.push((Key::Str(PyStr::from(key)), Json::Null));
        items.len() - 1
    });
    &mut items[position].1
}

fn json_str(text: &str) -> Json {
    Json::Str(PyStr::from(text))
}

/// tests/test_harness_ir_differential.py::test_distinct_order_proof_cannot_be_erased_from_portable_document
#[test]
fn test_distinct_order_proof_cannot_be_erased_from_portable_document() {
    let text = source("join_true").replace("select:", "select distinct:")
        + "    order by:\n        lhs.id\n";
    let document = document(&roots_main("distinct_order", &text));
    let records = (document.records.iter())
        .map(|r| match r.kind {
            K::Distinct => field(r, "order_proofs", ABSENT),
            _ => r.clone(),
        })
        .collect();
    assert_refused(&document, records);
}

/// tests/test_harness_ir_differential.py::test_matching_evidence_cannot_be_silently_dropped
#[test]
fn test_matching_evidence_cannot_be_silently_dropped() {
    let document = document(&roots_case("harness_join_eq"));
    for kind in [K::Condition, K::InputCorrespondence] {
        let records = document
            .records
            .iter()
            .filter(|r| r.kind != kind)
            .cloned()
            .collect();
        assert_refused(&document, records);
    }
}

/// tests/test_harness_ir_differential.py::test_set_maps_membership_and_types_are_required
#[test]
fn test_set_maps_membership_and_types_are_required() {
    let document = document(&roots_case("harness_set_except"));
    for kind in [K::SetOperand, K::SetFieldMap, K::TypeEquivalence] {
        let records = document
            .records
            .iter()
            .filter(|r| r.kind != kind)
            .cloned()
            .collect();
        assert_refused(&document, records);
    }
}

/// tests/test_harness_ir_differential.py::test_new_portable_evidence_is_closed_and_linked
#[test]
fn test_new_portable_evidence_is_closed_and_linked() {
    let original = roots_case("harness_flat");
    let first = request(&original.completed, 0);
    let document = document(&with_requests(original, &[first]));
    for (name, kind) in [
        ("scope", K::Condition),
        ("references", K::Condition),
        ("proof_root", K::Proof),
        ("order_proof", K::OrderProof),
        ("type_identity", K::TypeEquivalence),
    ] {
        let record = of(&document, kind).remove(0);
        let changed = match name {
            "scope" => field(&record, "scope", enumeration("unrelated_scope".into())),
            "references" => field(&record, "references", ABSENT),
            "proof_root" => field(
                &record,
                "roots",
                texts(vec![r#"{"kind":"foreign_root"}"#.into()]),
            ),
            "order_proof" => field(&record, "visible", ABSENT),
            _ => {
                let mut data = json_of(&record, "capability");
                *member(&mut data, "selected") = Json::Object(Vec::new());
                field(&record, "capability", json_text(&data))
            }
        };
        let records = substituted(&document, &[(at(&document, &record), changed)]);
        assert_refused(&document, records);
    }
}

/// tests/test_harness_ir_differential.py::test_capability_locator_and_canonical_final_roles_are_bound
#[test]
fn test_capability_locator_and_canonical_final_roles_are_bound() {
    let document = document(&roots_case("harness_distinct"));
    for component in ["kind", "owner", "field_position", "name", "final_kind"] {
        let (record, changed) = match component {
            "final_kind" => {
                let record = (of(&document, K::RowField).into_iter())
                    .find(|r| {
                        value(r, "semantic_source_kind")
                            .enumeration
                            .as_ref()
                            .and_then(|e| e.as_str())
                            == Some("ProjectCompletedOutputField")
                            && value(r, "final_kind")
                                .enumeration
                                .as_ref()
                                .and_then(|e| e.as_str())
                                == Some("relation_output")
                    })
                    .expect("a relation output row field");
                let changed = field(&record, "final_kind", enumeration("source_field".into()));
                (record, changed)
            }
            _ => {
                let record = of(&document, K::TypeEquivalence).remove(0);
                let mut data = json_of(&record, "capability");
                let selected = member(&mut data, "selected");
                match component {
                    "owner" => {
                        let identity = member(member(selected, "owner"), "identity");
                        *member(identity, "declared_name") = json_str("rows");
                    }
                    "kind" => *member(selected, "kind") = json_str("shape_field"),
                    "field_position" => {
                        *member(selected, "field_position") = Json::Int(PyInt::from(1i64))
                    }
                    _ => *member(selected, "name") = json_str("other"),
                }
                let changed = field(&record, "capability", json_text(&data));
                (record, changed)
            }
        };
        let records = substituted(&document, &[(at(&document, &record), changed)]);
        assert_refused(&document, records);
    }
}

/// tests/test_harness_ir_differential.py::test_order_binding_and_witness_corruptions_are_rejected
#[test]
fn test_order_binding_and_witness_corruptions_are_rejected() {
    let visible = document(&roots_case("harness_order_visible"));
    let strict = document(&roots_case("harness_order_strict"));
    for mutation in [
        "missing", "empty", "swap", "variant", "property", "seed", "fd_step",
    ] {
        let document = match mutation {
            "missing" | "empty" | "swap" | "variant" => &visible,
            _ => &strict,
        };
        let proofs = of(document, K::OrderProof);
        let proof = &proofs[0];
        let position = at(document, proof);
        let records = match mutation {
            "missing" => (document.records.iter().enumerate())
                .filter(|(i, _)| *i != position)
                .map(|(_, r)| r.clone())
                .collect(),
            _ => {
                let (key, new) = match mutation {
                    "empty" => ("targets", ABSENT),
                    "swap" => ("targets", value(&proofs[1], "targets").clone()),
                    "variant" => ("mode", enumeration("strict_fd".into())),
                    "property" => {
                        let other = (of(document, K::RelationalProperty).iter())
                            .map(|r| value(r, "ref").clone())
                            .find(|v| v != value(proof, "property"))
                            .expect("another property");
                        ("property", other)
                    }
                    "seed" => ("seed", value(proof, "requested").clone()),
                    _ => {
                        let steps = value(proof, "steps").texts[0].clone();
                        let mut data = loads(&steps, &mut Hooks::default()).expect("json");
                        *member(&mut data, "fact") = Json::Int(PyInt::from(1_000_000i64));
                        let dumped = dumps(&data, &DumpsOptions::default()).expect("dumps");
                        ("steps", texts(vec![dumped]))
                    }
                };
                substituted(document, &[(position, field(proof, key, new))])
            }
        };
        assert_refused(document, records);
    }
}

/// tests/test_harness_ir_differential.py::test_decimal_source_and_parent_corruptions_are_rejected
#[test]
fn test_decimal_source_and_parent_corruptions_are_rejected() {
    let document = document(&roots_case("harness_decimal_inherited"));
    let capabilities = of(&document, K::TypeEquivalence);
    let sources = of(&document, K::TypeParameterSource);
    for mutation in [
        "missing_source",
        "missing_parent",
        "source_swap",
        "alias",
        "parameters",
    ] {
        let records = match mutation {
            "missing_source" => {
                let position = at(&document, &sources[0]);
                (document.records.iter().enumerate())
                    .filter(|(i, _)| *i != position)
                    .map(|(_, r)| r.clone())
                    .collect()
            }
            _ => {
                let (target, replacement) = match mutation {
                    "missing_parent" => {
                        let target = (capabilities.iter())
                            .find(|r| !value(r, "parents").refs.is_empty())
                            .expect("a capability with parents");
                        (target, field(target, "parents", ABSENT))
                    }
                    "source_swap" => {
                        let target = (capabilities.iter())
                            .find(|r| value(r, "parameter_source").r#ref.is_some())
                            .expect("a capability with a parameter source");
                        let other = (sources.iter())
                            .find(|r| value(r, "ref") != value(target, "parameter_source"))
                            .expect("another source");
                        (
                            target,
                            field(target, "parameter_source", value(other, "ref").clone()),
                        )
                    }
                    "alias" => {
                        let target = &sources[0];
                        let mut data = json_of(target, "owner");
                        *member(member(&mut data, "identity"), "declared_name") =
                            json_str("WrongBase");
                        (target, field(target, "owner", json_text(&data)))
                    }
                    _ => {
                        let target = &sources[0];
                        (target, field(target, "parameters", integers(vec![10, 3])))
                    }
                };
                substituted(&document, &[(at(&document, target), replacement)])
            }
        };
        assert_refused(&document, records);
    }
}

/// tests/test_harness_ir_differential.py::test_convergence_rereview_fd_property_must_be_an_actual_input
#[test]
fn test_convergence_rereview_fd_property_must_be_an_actual_input() {
    let text = source("harness_order_strict").replace(
        "source rows: Row = postgres.table(\"rows\")",
        "source rows: Row = postgres.table(\"rows\")\nsource other: Row = postgres.table(\"other\")",
    );
    let document = document(&roots_main("fd_property", &text));
    let declared = |r#ref: &Ref| {
        (document.records.iter())
            .find(|r| {
                r.fields.iter().any(|f| f.key.as_str() == Some("ref"))
                    && value(r, "ref").r#ref.as_ref() == Some(r#ref)
            })
            .expect("a declared record")
            .clone()
    };
    let other = (of(&document, K::OwnerEntry).into_iter())
        .find(|r| {
            value(r, "declared_name")
                .text
                .as_ref()
                .and_then(|t| t.as_str())
                == Some("other")
        })
        .expect("the other owner");
    let prop_value = value(&other, "active_property").clone();
    let prop = declared(prop_value.r#ref.as_ref().expect("a ref"));
    let classes = value(&prop, "value_classes").refs.clone();
    assert_eq!(classes.len(), 2);
    let fact_ref = value(&prop, "value_fds").refs[0];
    let fact = declared(&fact_ref);
    assert_eq!(value(&fact, "determinants").refs, classes[..1]);
    assert_eq!(value(&fact, "dependents").refs, classes[1..]);
    let steps = format!(
        "{{\"fact\": {}, \"derived\": [{}]}}",
        fact_ref.position, classes[1].position
    );
    let records = (document.records.iter())
        .map(|record| match record.kind {
            K::OrderBinding | K::OrderProof => {
                let mut record = field(record, "property", prop_value.clone());
                record = field(&record, "seed", refs(classes[..1].to_vec()));
                record = field(&record, "requested", refs(classes[1..].to_vec()));
                if record.kind == K::OrderProof {
                    record = field(&record, "closure", refs(classes.clone()));
                    record = field(&record, "steps", texts(vec![steps.as_str().into()]));
                }
                record
            }
            _ => record.clone(),
        })
        .collect();
    assert_refused(&document, records);
}

/// tests/test_harness_ir_differential.py::test_convergence_rereview_decimal_source_metadata_is_closed
#[test]
fn test_convergence_rereview_decimal_source_metadata_is_closed() {
    let document = document(&roots_case("harness_decimal_direct"));
    let source = of(&document, K::TypeParameterSource).remove(0);
    for mutation in ["role", "span"] {
        let changes = match mutation {
            "role" => {
                let capability = of(&document, K::TypeEquivalence).remove(0);
                let mut data = json_of(&capability, "capability");
                *member(&mut data, "declaration_role") = json_str("unknown_role");
                vec![
                    (
                        at(&document, &capability),
                        field(&capability, "capability", json_text(&data)),
                    ),
                    (
                        at(&document, &source),
                        field(&source, "role", enumeration("unknown_role".into())),
                    ),
                ]
            }
            _ => {
                let mut site = json_of(&source, "site");
                *member(&mut site, "line") = Json::Int(PyInt::from(0i64));
                vec![(
                    at(&document, &source),
                    field(&source, "site", json_text(&site)),
                )]
            }
        };
        assert_refused(&document, substituted(&document, &changes));
    }
}

/// tests/test_harness_ir_differential.py::test_set_canonical_output_cannot_take_a_source_field_role
#[test]
fn test_set_canonical_output_cannot_take_a_source_field_role() {
    let document = document(&roots_case("harness_set_default"));
    let record = (of(&document, K::RowField).into_iter())
        .find(|r| {
            value(r, "semantic_source_kind")
                .enumeration
                .as_ref()
                .and_then(|e| e.as_str())
                == Some("ProjectCompletedSetOutputField")
        })
        .expect("a set output row field");
    let replacement = field(&record, "final_kind", enumeration("source_field".into()));
    assert_refused(
        &document,
        substituted(&document, &[(at(&document, &record), replacement)]),
    );
}

/// tests/test_harness_ir_differential.py::test_join_producer_correspondence_retains_valid_inputs_and_rejects_omission
#[test]
fn test_join_producer_correspondence_retains_valid_inputs_and_rejects_omission() {
    for form in [
        "direct",
        "historical",
        "self",
        "completed",
        "set",
        "accumulated",
    ] {
        let document = document(&roots_case(&format!("harness_producer_{form}")));
        let original = evaluate(&document);
        assert_eq!(original.status, Pure::Ok, "{form}");
        assert!(original.canonical_bytes.is_some());
        let inputs = of(&document, K::InputCorrespondence);
        assert!(!inputs.is_empty());
        let internal = inputs
            .iter()
            .filter(|r| value(r, "producer").r#ref.is_none())
            .count();
        assert_eq!(
            internal,
            if form == "accumulated" { 2 } else { 0 },
            "{form}"
        );
        if matches!(form, "self" | "set") {
            let [.., left, right] = &inputs[..] else {
                panic!("two inputs")
            };
            assert_eq!(value(left, "producer"), value(right, "producer"));
            assert_ne!(value(left, "use"), value(right, "use"));
        }
        for image in &inputs {
            if value(image, "producer").r#ref.is_none() {
                continue;
            }
            let changed = field(image, "producer", ABSENT);
            assert_refused(
                &document,
                substituted(&document, &[(at(&document, image), changed)]),
            );
        }
        assert_eq!(evaluate(&document), original);
    }
}

/// tests/test_harness_ir_differential.py::test_join_external_producer_links_fail_closed
#[test]
fn test_join_external_producer_links_fail_closed() {
    let document = document(&roots_case("harness_producer_direct"));
    assert!(evaluate(&document).canonical_bytes.is_some());
    let images = of(&document, K::InputCorrespondence);
    let [left, image] = &images[..] else {
        panic!("two input images")
    };
    let producer = value(image, "producer").clone();
    let owner = (of(&document, K::OwnerEntry).into_iter())
        .find(|r| *value(r, "ref") == producer)
        .expect("the producer's owner");
    let image_at = at(&document, image);
    for mutation in [
        "wrong_owner",
        "wrong_output",
        "dangling",
        "wrong_domain",
        "terminal",
        "use_owner",
    ] {
        let changes = match mutation {
            "wrong_owner" => vec![(
                image_at,
                field(image, "producer", value(left, "producer").clone()),
            )],
            "wrong_output" => vec![(
                image_at,
                field(image, "output", value(left, "output").clone()),
            )],
            "dangling" => {
                let mut r#ref = producer.r#ref.expect("a producer ref");
                r#ref.position = 999_999;
                vec![(image_at, field(image, "producer", pure_ref(r#ref)))]
            }
            "wrong_domain" => vec![(
                image_at,
                field(image, "producer", value(image, "output").clone()),
            )],
            "terminal" => {
                let mut changed = field(&owner, "variant", enumeration("terminal".into()));
                for key in ["active_output", "active_property"] {
                    changed = field(&changed, key, ABSENT);
                }
                changed = field(
                    &changed,
                    "terminal_reason",
                    enumeration("semantic_output_non_concrete".into()),
                );
                changed = field(
                    &changed,
                    "blocker_kind",
                    enumeration("ProjectEffectiveOutputTerminal".into()),
                );
                vec![(at(&document, &owner), changed)]
            }
            _ => {
                let r#use = (of(&document, K::Use).into_iter())
                    .find(|r| value(r, "ref") == value(image, "use"))
                    .expect("the image's use");
                vec![(
                    at(&document, &r#use),
                    field(&r#use, "owner", producer.clone()),
                )]
            }
        };
        assert_refused(&document, substituted(&document, &changes));
    }
}

/// tests/test_harness_ir_differential.py::test_join_internal_exemption_requires_the_actual_prefix
#[test]
fn test_join_internal_exemption_requires_the_actual_prefix() {
    let accumulated = source("harness_producer_accumulated");
    let tail = accumulated
        .split_once("query result:")
        .expect("a result query")
        .1;
    let text = format!("{accumulated}query other:{tail}");
    let document = document(&roots_main("internal_exemption", &text));
    assert!(evaluate(&document).canonical_bytes.is_some());
    let joins = of(&document, K::Algebra);
    assert_eq!(joins.len(), 6);
    let images = of(&document, K::InputCorrespondence);
    for mutation in [
        "external",
        "non_predecessor",
        "self",
        "forward",
        "other_owner",
        "right_internal",
        "populated_internal",
    ] {
        let mut image = &images[4];
        let mut incoming = value(image, "output").clone();
        let mut producer = ABSENT;
        match mutation {
            "external" => incoming = value(&images[0], "output").clone(),
            "non_predecessor" => incoming = value(&joins[0], "output").clone(),
            "self" => incoming = value(&joins[2], "output").clone(),
            "forward" => {
                image = &images[2];
                incoming = value(&joins[2], "output").clone();
            }
            "other_owner" => incoming = value(&joins[4], "output").clone(),
            // `incoming` stays the output of `images[4]`, as in Python.
            "right_internal" => image = &images[5],
            _ => producer = value(&images[0], "producer").clone(),
        }
        let r#use = (of(&document, K::Use).into_iter())
            .find(|r| value(r, "ref") == value(image, "use"))
            .expect("the image's use");
        let changed_image = field(
            &field(image, "producer", producer),
            "output",
            incoming.clone(),
        );
        let changed_use = field(&r#use, "output", incoming);
        let changes = [
            (at(&document, image), changed_image),
            (at(&document, &r#use), changed_use),
        ];
        assert_refused(&document, substituted(&document, &changes));
    }
}
