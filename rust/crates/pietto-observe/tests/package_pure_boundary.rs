//! Differential test of `package_pure_boundary` against the oracle's dump.

use crate::support;

use pietto_observe::_project::package_pure_boundary::{
    PackagePureDocument, PackagePureField, PackagePureRecord, PackagePureTag, PackagePureValue,
    evaluate_package_document,
};
use support::{Case, Expected};

fn tag(value: &str) -> PackagePureTag {
    match value {
        "s" => PackagePureTag::Text,
        "i" => PackagePureTag::Integer,
        "e" => PackagePureTag::Enumeration,
        "n" => PackagePureTag::Absent,
        other => panic!("unknown package tag {other:?}"),
    }
}

fn evaluate(case: &Case) -> Expected {
    let document = PackagePureDocument {
        records: case
            .records
            .iter()
            .map(|record| PackagePureRecord {
                kind: record.kind.clone(),
                fields: record
                    .fields
                    .iter()
                    .map(|field| PackagePureField {
                        key: field.key.clone(),
                        value: PackagePureValue {
                            tag: tag(&field.tag),
                            text: field.text.clone(),
                            integer: field.integer,
                        },
                    })
                    .collect(),
            })
            .collect(),
    };
    let outcome = evaluate_package_document(&document);
    Expected::Outcome {
        status: outcome.status.value().to_owned(),
        record: outcome.record_position,
        field: outcome.field_position,
        bytes: outcome.canonical_bytes,
    }
}

#[test]
fn package_pure_boundary_matches_the_oracle() {
    support::check("package", evaluate);
}
