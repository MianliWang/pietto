//! Corpus runners shared by this lane's ports: the frozen differential vectors
//! (`tests/fixtures/<name>.vectors`, with the oracle's outcomes) in the Python
//! corpus order, with each vector's boundary, classification and purposes
//! (`tests/fixtures/<name>.purposes`, written by
//! `stage2/prep/l5fp-front1/dump_purposes.py` from the base tree's vectors modules;
//! `extension.purposes` keeps only its catalog rows since the inspection boundary
//! retired with PC2.09).

use std::path::PathBuf;

use pietto_observe::semantic::extension_catalog_pure_boundary::{
    ExtensionCatalogPureDocument, ExtensionCatalogPureField, ExtensionCatalogPureTag, ExtensionCatalogPureValue,
    evaluate_extension_catalog_document,
};

use crate::support::{self, Expected, RawNode};

fn read(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// One vector of a Python differential corpus, in corpus order.
pub struct Vector {
    pub id: String,
    pub boundary: String,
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

/// The frozen catalog-boundary documents by vector id.
pub fn catalog_documents() -> Vec<(String, ExtensionCatalogPureDocument)> {
    support::parse_tree(&read("catalog.vectors"))
        .into_iter()
        .map(|case| (case.id, ExtensionCatalogPureDocument { root: case.root.as_ref().map(catalog_value) }))
        .collect()
}

/// `_pietto_project_extension_differential._run_corpus()`: its catalog boundary in corpus order
/// (the inspection boundary retired with PC2.09).
pub fn extension_rows() -> Vec<Row> {
    let cases = support::parse_tree(&read("catalog.vectors"))
        .into_iter()
        .map(|case| {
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
            (case.id, actual, case.expected)
        })
        .collect();
    rows("extension", cases)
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
