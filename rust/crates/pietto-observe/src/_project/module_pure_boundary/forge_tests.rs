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

#[test]
fn lineage_paths_with_the_same_root_compare_their_intermediate_names() {
    fn value<'a>(record: &'a mut ProjectPureRecord, key: &str) -> &'a mut ProjectPureValue {
        &mut record.fields.iter_mut().find(|f| super::is(&f.key, key)).expect("declared field").value
    }

    let case = support::dumps("module")
        .into_iter()
        .flat_map(|(_, cases)| cases)
        .find(|case| case.id == "direct_and_renamed_lineage")
        .expect("lineage example");
    let mut original = document(&case);
    let start = original.records.iter().position(|r| super::is(&r.kind, "row_lineage_path")).expect("path");
    value(&mut original.records[start - 1], "paths").integer = Some(2);

    // Replace the direct path with two paths from id through an alias back to id.
    let path = |ordinal, alias: &str| {
        let mut root = original.records[start].clone();
        let mut first = original.records[start + 1].clone();
        value(&mut root, "path").integer = Some(ordinal);
        value(&mut root, "hops").integer = Some(2);
        value(&mut first, "path").integer = Some(ordinal);
        value(&mut first, "projection_kind").text = Some("renamed".into());
        let mut last = first.clone();
        value(&mut last, "hop").integer = Some(1);
        value(&mut first, "upstream_field_name").text = Some(alias.into());
        value(&mut last, "output_field_name").text = Some(alias.into());
        [root, first, last]
    };
    for (alias, status) in [("y", ProjectPureStatus::Ok), ("x", ProjectPureStatus::InconsistentScopeRelation)] {
        let mut trial = original.clone();
        let first = path(0, "x");
        let second = start + first.len();
        trial.records.splice(start..start + 2, first.into_iter().chain(path(1, alias)));
        let outcome = evaluate_pure_document(&trial).expect("an outcome");
        assert_eq!(outcome.status, status);
        assert_eq!(outcome.record_position, (alias == "x").then_some(second));
    }
}
