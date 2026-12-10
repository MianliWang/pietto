//! In-crate forge tests of `module_pure_boundary` (lane l5fp-front2): the validator's private
//! pass, counted under `cargo test` only.

use std::cell::Cell;

use pyvalue::PyStr;

use super::{
    ProjectPureDocument, ProjectPureField, ProjectPureRecord, ProjectPureStatus, ProjectPureTag, ProjectPureValue,
    evaluate_pure_document,
};

#[path = "../../../tests/support/mod.rs"]
mod support;

thread_local! {
    /// The calls of `validate_fields` on this thread.
    pub(super) static VALIDATED: Cell<usize> = const { Cell::new(0) };
}

/// The portable document of one dumped case.
pub(super) fn document(case: &support::Case) -> ProjectPureDocument {
    let tag = |value: &str| match value {
        "s" => ProjectPureTag::Text,
        "i" => ProjectPureTag::Integer,
        "e" => ProjectPureTag::Enumeration,
        "b" => ProjectPureTag::Boolean,
        "n" => ProjectPureTag::Absent,
        other => panic!("unknown module tag {other:?}"),
    };
    ProjectPureDocument {
        records: (case.records.iter())
            .map(|record| ProjectPureRecord {
                kind: record.kind.clone(),
                fields: (record.fields.iter())
                    .map(|field| ProjectPureField {
                        key: PyStr::clone(&field.key),
                        value: ProjectPureValue {
                            tag: tag(&field.tag),
                            text: field.text.clone(),
                            integer: field.integer,
                            boolean: field.boolean,
                        },
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// tests/test_semantic_rust_ready_pure_boundaries_differential_vectors.py::test_document_validation_visits_each_record_exactly_once
#[test]
fn test_document_validation_visits_each_record_exactly_once() {
    let mut accepted = 0;
    for (_, cases) in support::dumps("module") {
        for case in &cases {
            let support::Expected::Outcome { status, .. } = &case.expected else {
                continue;
            };
            if status != "ok" {
                continue;
            }
            let document = document(case);
            VALIDATED.set(0);
            let outcome = evaluate_pure_document(&document).expect("an outcome");
            assert_eq!(outcome.status, ProjectPureStatus::Ok, "{}", case.id);
            assert_eq!(VALIDATED.get(), document.records.len(), "{}", case.id);
            accepted += 1;
        }
    }
    assert!(accepted > 0);
}
