//! Differential test of `capability_pure_boundary` against the oracle's dump.

use crate::support;

use pietto_observe::_project::capability_pure_boundary::{
    CapabilityPureDocument, CapabilityPureField, CapabilityPureRecord, CapabilityPureTag, CapabilityPureValue,
    evaluate_capability_document,
};
use support::{Case, Expected};

fn tag(value: &str) -> CapabilityPureTag {
    match value {
        "s" => CapabilityPureTag::Text,
        "i" => CapabilityPureTag::Integer,
        "e" => CapabilityPureTag::Enumeration,
        "b" => CapabilityPureTag::Boolean,
        "n" => CapabilityPureTag::Absent,
        other => panic!("unknown capability tag {other:?}"),
    }
}

fn evaluate(case: &Case) -> Expected {
    let document = CapabilityPureDocument {
        records: case
            .records
            .iter()
            .map(|record| CapabilityPureRecord {
                kind: record.kind.clone(),
                fields: record
                    .fields
                    .iter()
                    .map(|field| CapabilityPureField {
                        key: field.key.clone(),
                        value: CapabilityPureValue {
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
    let outcome = evaluate_capability_document(&document);
    Expected::Outcome {
        status: outcome.status.value().to_owned(),
        record: outcome.record_position,
        field: outcome.field_position,
        bytes: outcome.canonical_bytes,
    }
}

#[test]
fn capability_pure_boundary_matches_the_oracle() {
    support::check("capability", evaluate);
}
