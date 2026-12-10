//! Corpus runners shared by this lane's ports: the frozen differential vectors
//! (`tests/fixtures/<name>.vectors`, with the oracle's outcomes) in the Python
//! corpus order, with each vector's boundary, classification and purposes
//! (`tests/fixtures/<name>.purposes`, written by
//! `stage2/prep/l5fp-front1/dump_purposes.py` from the base tree's vectors modules).

use std::path::PathBuf;

use pietto_observe::_project::capability_pure_boundary::{
    CapabilityPureDocument, CapabilityPureField, CapabilityPureRecord, CapabilityPureTag, CapabilityPureValue,
    evaluate_capability_document,
};
use pietto_observe::_project::extension_catalog_inspection_pure_boundary::{
    ExtensionCatalogInspectionPureDocument, ExtensionCatalogInspectionPureTag, ExtensionCatalogInspectionPureValue,
    evaluate_extension_catalog_inspection_document,
};
use pietto_observe::_project::package_pure_boundary::{
    PackagePureDocument, PackagePureField, PackagePureRecord, PackagePureTag, PackagePureValue,
    evaluate_package_document,
};
use pietto_observe::semantic::extension_catalog_pure_boundary::{
    ExtensionCatalogPureDocument, ExtensionCatalogPureField, ExtensionCatalogPureTag, ExtensionCatalogPureValue,
    evaluate_extension_catalog_document,
};
use sha2::{Digest, Sha256};

use crate::support::{self, Case, Expected, RawNode};

fn read(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// One vector of a Python differential corpus, in corpus order.
pub struct Vector {
    pub id: String,
    pub boundary: String,
    pub classification: String,
    pub purposes: Vec<String>,
}

pub fn vectors(name: &str) -> Vec<Vector> {
    read(&format!("{name}.purposes"))
        .lines()
        .map(|line| {
            let t: Vec<&str> = line.split('\t').collect();
            Vector {
                id: t[0].to_owned(),
                boundary: t[1].to_owned(),
                classification: t[2].to_owned(),
                purposes: t[3].split(',').map(str::to_owned).collect(),
            }
        })
        .collect()
}

/// One evaluated vector: the Rust outcome and whether it equals the oracle's.
pub struct Row {
    pub vector: Vector,
    pub actual: Expected,
    pub matched: bool,
}

impl Row {
    pub fn status(&self) -> &str {
        match &self.actual {
            Expected::Outcome { status, .. } => status,
            Expected::Exception(text) => panic!("{}: raised {text}", self.vector.id),
        }
    }

    pub fn coordinates(&self) -> (String, String) {
        let show = |n: &Option<usize>| n.map_or_else(|| "-".to_owned(), |n| n.to_string());
        match &self.actual {
            Expected::Outcome { record, field, .. } => (show(record), show(field)),
            Expected::Exception(text) => panic!("{}: raised {text}", self.vector.id),
        }
    }

    pub fn bytes(&self) -> Option<&[u8]> {
        match &self.actual {
            Expected::Outcome { bytes, .. } => bytes.as_deref(),
            Expected::Exception(text) => panic!("{}: raised {text}", self.vector.id),
        }
    }

    /// `str(matched)` as the Python digests print it.
    pub fn matched_text(&self) -> &'static str {
        if self.matched { "True" } else { "False" }
    }
}

fn rows(name: &str, cases: Vec<(String, Expected, Expected)>) -> Vec<Row> {
    vectors(name)
        .into_iter()
        .map(|vector| {
            let (_, actual, expected) = cases
                .iter()
                .find(|(id, _, _)| *id == vector.id)
                .unwrap_or_else(|| panic!("{name}: no fixture case {}", vector.id));
            let actual = match actual {
                Expected::Outcome { status, record, field, bytes } => {
                    Expected::Outcome { status: status.clone(), record: *record, field: *field, bytes: bytes.clone() }
                }
                Expected::Exception(text) => Expected::Exception(text.clone()),
            };
            let matched = actual == *expected;
            Row { vector, actual, matched }
        })
        .collect()
}

pub fn capability_document(case: &Case) -> CapabilityPureDocument {
    let tag = |value: &str| match value {
        "s" => CapabilityPureTag::Text,
        "i" => CapabilityPureTag::Integer,
        "e" => CapabilityPureTag::Enumeration,
        "b" => CapabilityPureTag::Boolean,
        "n" => CapabilityPureTag::Absent,
        other => panic!("unknown capability tag {other:?}"),
    };
    CapabilityPureDocument {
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
    }
}

pub fn package_document(case: &Case) -> PackagePureDocument {
    let tag = |value: &str| match value {
        "s" => PackagePureTag::Text,
        "i" => PackagePureTag::Integer,
        "e" => PackagePureTag::Enumeration,
        "n" => PackagePureTag::Absent,
        other => panic!("unknown package tag {other:?}"),
    };
    PackagePureDocument {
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
    }
}

pub fn catalog_value(node: &RawNode) -> ExtensionCatalogPureValue {
    ExtensionCatalogPureValue {
        tag: match node.tag.as_str() {
            "n" => ExtensionCatalogPureTag::Absent,
            "b" => ExtensionCatalogPureTag::Boolean,
            "i" => ExtensionCatalogPureTag::Integer,
            "s" => ExtensionCatalogPureTag::Text,
            "e" => ExtensionCatalogPureTag::Enumeration,
            "t" => ExtensionCatalogPureTag::Tuple,
            "d" => ExtensionCatalogPureTag::Record,
            "?" => ExtensionCatalogPureTag::Unknown,
            other => panic!("unknown catalog tag {other:?}"),
        },
        text: node.text.clone(),
        integer: node.integer,
        boolean: node.boolean,
        enum_type: node.enum_type.clone(),
        enum_value: node.enum_value.clone(),
        items: node.items.iter().map(catalog_value).collect(),
        record_kind: node.record_kind.clone(),
        fields: node
            .fields
            .iter()
            .map(|(key, child)| ExtensionCatalogPureField { key: key.clone(), value: catalog_value(child) })
            .collect(),
    }
}

fn inspection_value(node: &RawNode) -> ExtensionCatalogInspectionPureValue {
    ExtensionCatalogInspectionPureValue {
        tag: match node.tag.as_str() {
            "n" => ExtensionCatalogInspectionPureTag::Absent,
            "b" => ExtensionCatalogInspectionPureTag::Boolean,
            "i" => ExtensionCatalogInspectionPureTag::Integer,
            "s" => ExtensionCatalogInspectionPureTag::Text,
            "e" => ExtensionCatalogInspectionPureTag::Enumeration,
            "t" => ExtensionCatalogInspectionPureTag::Tuple,
            "?" => ExtensionCatalogInspectionPureTag::Unknown,
            other => panic!("unknown inspection tag {other:?}"),
        },
        text: node.text.clone(),
        integer: node.integer,
        boolean: node.boolean,
        enum_type: node.enum_type.clone(),
        enum_value: node.enum_value.clone(),
        items: node.items.iter().map(inspection_value).collect(),
    }
}

/// The frozen catalog-boundary documents by vector id.
pub fn catalog_documents() -> Vec<(String, ExtensionCatalogPureDocument)> {
    support::parse_tree(&read("catalog.vectors"))
        .into_iter()
        .map(|case| (case.id, ExtensionCatalogPureDocument { root: case.root.as_ref().map(catalog_value) }))
        .collect()
}

fn flat(name: &str, evaluate: impl Fn(&Case) -> Expected) -> Vec<(String, Expected, Expected)> {
    support::parse(&read(&format!("{name}.vectors")))
        .into_iter()
        .map(|case| {
            let actual = evaluate(&case);
            (case.id, actual, case.expected)
        })
        .collect()
}

/// `_run_corpus()` of `test_harness_capability_differential.py`.
pub fn capability_rows() -> Vec<Row> {
    rows(
        "capability",
        flat("capability", |case| {
            let outcome = evaluate_capability_document(&capability_document(case));
            Expected::Outcome {
                status: outcome.status.value().to_owned(),
                record: outcome.record_position,
                field: outcome.field_position,
                bytes: outcome.canonical_bytes,
            }
        }),
    )
}

/// `_run_corpus()` of `test_project_package_pure_boundary_differential_and_e2e.py`.
pub fn package_rows() -> Vec<Row> {
    rows(
        "package",
        flat("package", |case| {
            let outcome = evaluate_package_document(&package_document(case));
            Expected::Outcome {
                status: outcome.status.value().to_owned(),
                record: outcome.record_position,
                field: outcome.field_position,
                bytes: outcome.canonical_bytes,
            }
        }),
    )
}

/// `_pietto_project_extension_differential._run_corpus()`: both boundaries in corpus order.
pub fn extension_rows() -> Vec<Row> {
    let mut cases = Vec::new();
    for case in support::parse_tree(&read("catalog.vectors")) {
        let document = ExtensionCatalogPureDocument { root: case.root.as_ref().map(catalog_value) };
        let actual = match evaluate_extension_catalog_document(&document) {
            Ok(o) => Expected::Outcome {
                status: o.status.value().to_owned(),
                record: o.item_position,
                field: o.field_position,
                bytes: o.canonical_bytes,
            },
            Err(error) => Expected::Exception(format!("{}: {}", error.kind.name(), error.message)),
        };
        cases.push((format!("catalog:{}", case.id), actual, case.expected));
    }
    for case in support::parse_tree(&read("inspection.vectors")) {
        let document = ExtensionCatalogInspectionPureDocument { root: case.root.as_ref().map(inspection_value) };
        let actual = match evaluate_extension_catalog_inspection_document(&document) {
            Ok(o) => Expected::Outcome {
                status: o.status.value().to_owned(),
                record: o.item_position,
                field: o.field_position,
                bytes: o.canonical_bytes,
            },
            Err(error) => Expected::Exception(format!("{}: {}", error.kind.name(), error.message)),
        };
        cases.push((format!("inspection:{}", case.id), actual, case.expected));
    }
    let mut vectors = vectors("extension");
    for vector in &mut vectors {
        vector.id = format!("{}:{}", vector.boundary, vector.id);
    }
    vectors
        .into_iter()
        .map(|mut vector| {
            let (_, actual, expected) =
                cases.iter().find(|(id, _, _)| *id == vector.id).unwrap_or_else(|| panic!("no case {}", vector.id));
            let actual = match actual {
                Expected::Outcome { status, record, field, bytes } => {
                    Expected::Outcome { status: status.clone(), record: *record, field: *field, bytes: bytes.clone() }
                }
                Expected::Exception(text) => Expected::Exception(text.clone()),
            };
            let matched = actual == *expected;
            vector.id = vector.id.split_once(':').expect("boundary prefix").1.to_owned();
            Row { vector, actual, matched }
        })
        .collect()
}

/// The `_corpus_digest()` of the capability corpus.
pub fn capability_digest(rows: &[Row]) -> String {
    let payload: Vec<String> = rows
        .iter()
        .map(|row| {
            let (record, field) = row.coordinates();
            format!("{}:{}:{record}:{field}:{}", row.vector.id, row.status(), row.matched_text())
        })
        .collect();
    sha256_hex(payload.join("\n").as_bytes())
}

/// The `_corpus_digest()` of the package corpus.
pub fn package_digest(rows: &[Row]) -> String {
    let payload: Vec<String> =
        rows.iter().map(|row| format!("{}:{}:{}", row.vector.id, row.status(), row.matched_text())).collect();
    sha256_hex(payload.join("\n").as_bytes())
}

/// `_pietto_project_extension_differential._corpus_digest()`.
pub fn extension_digest(rows: &[Row]) -> String {
    let payload: Vec<String> = rows
        .iter()
        .map(|row| {
            let (item, field) = row.coordinates();
            format!("{}:{}:{}:{item}:{field}:{}", row.vector.id, row.vector.boundary, row.status(), row.matched_text())
        })
        .collect();
    sha256_hex(payload.join("\n").as_bytes())
}

/// Python's identifier rule for vector ids (`_IDENTIFIER_CHARACTERS`).
pub fn check_vector_shape(rows: &[Row]) {
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let id = &row.vector.id;
        assert!(
            !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "{id}"
        );
        assert!(seen.insert(id.clone()), "duplicate vector id {id}");
        assert!(!row.vector.purposes.is_empty() && row.vector.purposes.iter().all(|p| !p.is_empty()), "{id}");
    }
}

/// Source-level witness for the Python ambient-state monkeypatches: the
/// evaluator's module names no file, directory, environment, clock, process
/// or randomness API.
pub fn assert_no_ambient_api(source: &str) {
    for forbidden in [
        "std::fs",
        "std::env",
        "std::net",
        "std::process",
        "std::time",
        "std::io",
        "File::",
        "OpenOptions",
        "current_dir",
        "read_dir",
        "getrandom",
        "thread_rng",
    ] {
        assert!(!source.contains(forbidden), "pure evaluator names {forbidden}");
    }
}
