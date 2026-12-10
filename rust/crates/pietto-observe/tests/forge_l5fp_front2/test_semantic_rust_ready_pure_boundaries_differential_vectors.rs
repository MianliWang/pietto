//! `tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py` (base `c32efdd`).
//!
//! The Python differential corpus (`_pietto_differential_vectors`) is the oracle's dump
//! `tests/fixtures/module.vectors`; its harness checks are `common`.

use pietto_observe::_project::module_pure_boundary::{
    ProjectPureDocument, ProjectPureOutcome, ProjectPureRecord, ProjectPureStatus, ProjectPureTag,
    evaluate_pure_document, pure_boolean, pure_enumeration, pure_integer, pure_text,
};
use pyvalue::{PyError, PyErrorKind, PyStr};

use super::common::{Case, Expected, compare, corpus, document, run_corpus, status, validate_corpus};

/// `pytest.raises(ValueError, match=pattern)` on `result`.
fn assert_value_error(result: Result<(), PyError>, pattern: &str) {
    let error = result.expect_err(pattern);
    assert_eq!(error.kind, PyErrorKind::ValueError, "{}", error.message);
    assert!(error.message.contains(pattern), "{}", error.message);
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_portable_value_carriers_reject_non_primitive_payloads
///
/// type-enforced: `ProjectPureValue.tag: ProjectPureTag`, `pure_text(PyStr)`,
/// `pure_integer(i128)` (no `bool`), `pure_boolean(bool)`, `pure_enumeration(PyStr)`,
/// `ProjectPureField.value: ProjectPureValue`, `ProjectPureRecord.fields: Vec<ProjectPureField>`
/// and `ProjectPureDocument.records: Vec<ProjectPureRecord>` hold no other payload
/// (`compile_fail` doctests on `pietto_observe::ForgeWitnesses`); each carrier keeps its tag.
#[test]
fn test_portable_value_carriers_reject_non_primitive_payloads() {
    let carriers = [
        (pure_text(PyStr::from("k")), ProjectPureTag::Text),
        (pure_integer(1), ProjectPureTag::Integer),
        (pure_boolean(true), ProjectPureTag::Boolean),
        (pure_enumeration(PyStr::from("local_declaration")), ProjectPureTag::Enumeration),
    ];
    for (value, tag) in carriers {
        assert_eq!(value.tag, tag);
    }
    assert_eq!(pure_integer(1).integer, Some(1));
    assert_eq!(pure_boolean(true).boolean, Some(true));
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_portable_outcome_atomicity_is_enforced
#[test]
fn test_portable_outcome_atomicity_is_enforced() {
    let outcome = |status, canonical_bytes: Option<&[u8]>, record_position, field_position| {
        ProjectPureOutcome {
            status,
            canonical_bytes: canonical_bytes.map(<[u8]>::to_vec),
            record_position,
            field_position,
        }
        .__post_init__()
    };
    assert_value_error(outcome(ProjectPureStatus::Ok, None, None, None), "carries its payload");
    assert_value_error(outcome(ProjectPureStatus::Ok, Some(b"x\n"), Some(0), None), "carries no coordinate");
    assert_value_error(outcome(ProjectPureStatus::EmptyDocument, Some(b"x\n"), None, None), "carries no payload");
    assert_value_error(
        outcome(ProjectPureStatus::FieldKeyMismatch, None, None, Some(1)),
        "requires its record coordinate",
    );
    // Every outcome the boundary returns is atomic.
    for case in corpus() {
        let outcome = evaluate_pure_document(&document(&case)).expect("an outcome");
        outcome.__post_init__().expect("an atomic outcome");
    }
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_invalid_documents_never_raise_from_the_portable_boundary
#[test]
fn test_invalid_documents_never_raise_from_the_portable_boundary() {
    let cases = corpus();
    let mut documents: Vec<ProjectPureDocument> = cases.iter().map(document).collect();
    documents.push(ProjectPureDocument::default());
    documents.push(ProjectPureDocument {
        records: vec![ProjectPureRecord { kind: PyStr::from("unknown"), fields: vec![] }],
    });
    for document in &documents {
        evaluate_pure_document(document).expect("a normalized outcome, never an exception");
    }
    // A value a rule looks up in a collected ledger is the shape most likely to escape as an
    // exception rather than a rejection, so every text field of every accepted document is
    // replaced by one that appears nowhere.
    let foreign = pure_text(PyStr::from("foreign.pietto"));
    let mut swept = 0;
    for case in cases.iter().filter(|case| status(case) == Some("ok")) {
        let accepted = document(case);
        for (position, record) in accepted.records.iter().enumerate() {
            for (index, field) in record.fields.iter().enumerate() {
                if field.value.tag != ProjectPureTag::Text {
                    continue;
                }
                let mut mutated = accepted.clone();
                mutated.records[position].fields[index].value = foreign.clone();
                evaluate_pure_document(&mutated).expect("a normalized outcome");
                swept += 1;
            }
        }
    }
    assert_eq!(swept, 838);
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_vector_expected_outputs_are_stored_literals
///
/// The expected payloads are reviewed hex literals in the committed dump, never derived at run
/// time; the test binary reads them only (`support` has no writer).
#[test]
fn test_vector_expected_outputs_are_stored_literals() {
    let dump =
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/module.vectors"))
            .expect("the committed dump");
    let stored: Vec<&str> = (dump.lines())
        .filter(|line| line.starts_with("O\tok\t"))
        .map(|line| line.rsplit('\t').next().expect("a payload"))
        .collect();
    assert!(!stored.is_empty());
    for payload in &stored {
        assert!(payload.len() % 2 == 0 && payload.bytes().all(|b| b.is_ascii_hexdigit()), "{payload}");
    }
    let accepted = corpus().iter().filter(|case| status(case) == Some("ok")).count();
    assert_eq!(stored.len(), accepted);
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_vector_expected_outputs_are_not_silently_regenerated
///
/// The Rust harness has no authoring mode (the oracle dump tool writes the fixture), so a
/// disagreement is only ever reported.
#[test]
fn test_vector_expected_outputs_are_not_silently_regenerated() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/module.vectors");
    let before = std::fs::read(&fixture).expect("the fixture");

    let mut cases = corpus();
    let target = (cases.iter()).position(|case| status(case) == Some("ok")).expect("an accepted vector");
    let Expected::Outcome { bytes, .. } = &mut cases[target].expected else { unreachable!() };
    bytes.as_mut().expect("a payload").extend(b"x\n");
    let failed = run_corpus(&cases).expect("a valid corpus");
    assert_eq!(failed, [(cases[target].id.clone(), "canonical_bytes")]);

    // A rejection whose coordinates disagree is a real authoring disagreement too.
    let mut shifted = corpus();
    let index = (shifted.iter())
        .position(|case| matches!(case.expected, Expected::Outcome { record: Some(_), .. }))
        .expect("a coordinated rejection");
    let Expected::Outcome { record, .. } = &mut shifted[index].expected else { unreachable!() };
    *record = record.map(|position| position + 5);
    let failed = run_corpus(&shifted).expect("a valid corpus");
    let details: Vec<_> = failed.iter().map(|(_, detail)| *detail).collect();
    assert_eq!(details, ["record_position"]);
    assert_eq!(run_corpus(&corpus()).expect("a valid corpus"), []);
    assert_eq!(std::fs::read(&fixture).expect("the fixture"), before);
}

/// One forgery of a dumped expectation, and the vector it applies to.
type Mutate<'a> = &'a dyn Fn(&mut Expected);
type Pick<'a> = &'a dyn Fn(&Case) -> bool;

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_harness_fails_closed_on_malformed_vectors
///
/// type-enforced: the format marker (the dump's line grammar; an unknown line panics in
/// `support::parse`), a corpus that is not a sequence (`&[Case]`) and an identifier that is not
/// text (`Case.id: String`).
#[test]
fn test_harness_fails_closed_on_malformed_vectors() {
    let malformed = |mutate: Mutate, pick: Pick| {
        let mut cases = corpus();
        let position = cases.iter().position(pick).expect("a vector");
        mutate(&mut cases[position].expected);
        let case = cases.swap_remove(position);
        validate_corpus(&[case]).expect_err("a malformed vector")
    };
    let accepted = |case: &Case| status(case) == Some("ok");
    let rejected = |case: &Case| status(case).is_some_and(|status| status != "ok");
    let coordinated = |case: &Case| {
        status(case).is_some_and(|status| !["ok", "empty_document", "missing_header_record"].contains(&status))
    };
    let cases: [(Mutate, Pick, &str); 4] = [
        (
            &|expected| {
                if let Expected::Outcome { bytes, .. } = expected {
                    *bytes = None;
                }
            },
            &accepted,
            "malformed",
        ),
        (
            &|expected| {
                if let Expected::Outcome { record, .. } = expected {
                    *record = Some(1);
                }
            },
            &accepted,
            "malformed",
        ),
        (
            &|expected| {
                if let Expected::Outcome { bytes, .. } = expected {
                    *bytes = Some(b"x\n".to_vec());
                }
            },
            &rejected,
            "malformed",
        ),
        (
            &|expected| {
                if let Expected::Outcome { record, field, .. } = expected {
                    (*record, *field) = (None, None);
                }
            },
            &coordinated,
            "requires a record coordinate",
        ),
    ];
    for (mutate, pick, pattern) in cases {
        let error = malformed(mutate, pick);
        assert!(error.contains(pattern), "{error}");
    }
    let error = validate_corpus(&[]).expect_err("an empty corpus");
    assert!(error.contains("must not be empty"), "{error}");
    validate_corpus(&corpus()).expect("the committed corpus is exact");
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_harness_fails_closed_on_duplicate_vector_identities
#[test]
fn test_harness_fails_closed_on_duplicate_vector_identities() {
    let mut first = corpus().into_iter();
    let repeated = corpus().swap_remove(0);
    let three = [first.next().expect("a vector"), first.next().expect("a vector"), repeated];
    let error = validate_corpus(&three).expect_err("a duplicate");
    assert!(error.contains("duplicate"), "{error}");
    let two = [corpus().swap_remove(0), corpus().swap_remove(0)];
    let error = run_corpus(&two).expect_err("a duplicate");
    assert!(error.contains("duplicate"), "{error}");
    // The committed dump declares each identifier once.
    let cases = corpus();
    let identifiers: std::collections::HashSet<_> = cases.iter().map(|case| &case.id).collect();
    assert_eq!(identifiers.len(), cases.len());
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_document_validation_derives_scope_keys_once_per_kind
///
/// type-enforced: the scope key sets are the `const` tables `SUBSET_KEYS` and `COLLECTED_KEYS`
/// (`module_pure_boundary/declarations.rs`), so no evaluation derives them again; every
/// accepted vector still evaluates.
#[test]
fn test_document_validation_derives_scope_keys_once_per_kind() {
    for case in corpus().iter().filter(|case| status(case) == Some("ok")) {
        let outcome = evaluate_pure_document(&document(case)).expect("an outcome");
        assert_eq!(outcome.status, ProjectPureStatus::Ok, "{}", case.id);
        assert_eq!(compare(case, &outcome), None, "{}", case.id);
    }
}
