//! Differential test of `module_pure_boundary` against the oracle's dump.

use crate::support;

use pietto_observe::_project::module_pure_boundary::{
    ProjectPureDocument, ProjectPureField, ProjectPureRecord, ProjectPureTag, ProjectPureValue, evaluate_pure_document,
};
use support::{Case, Expected};

fn tag(value: &str) -> ProjectPureTag {
    match value {
        "s" => ProjectPureTag::Text,
        "i" => ProjectPureTag::Integer,
        "e" => ProjectPureTag::Enumeration,
        "b" => ProjectPureTag::Boolean,
        "n" => ProjectPureTag::Absent,
        other => panic!("unknown module tag {other:?}"),
    }
}

fn evaluate(case: &Case) -> Expected {
    let document = ProjectPureDocument {
        records: case
            .records
            .iter()
            .map(|record| ProjectPureRecord {
                kind: record.kind.clone(),
                fields: record
                    .fields
                    .iter()
                    .map(|field| ProjectPureField {
                        key: field.key.clone(),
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
    };
    match evaluate_pure_document(&document) {
        Ok(outcome) => Expected::Outcome {
            status: outcome.status.value().to_owned(),
            record: outcome.record_position,
            field: outcome.field_position,
            bytes: outcome.canonical_bytes,
        },
        Err(error) => Expected::Exception(format!("{}: {}", error.kind.name(), error.message)),
    }
}

#[test]
fn module_pure_boundary_matches_the_oracle() {
    support::check("module", evaluate);
}
