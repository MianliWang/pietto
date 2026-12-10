//! Differential test of `semantic::extension_catalog_pure_boundary` against the oracle's dump.

use crate::support;

use pietto_observe::semantic::extension_catalog_pure_boundary::{
    ExtensionCatalogPureDocument, ExtensionCatalogPureField, ExtensionCatalogPureTag, ExtensionCatalogPureValue,
    evaluate_extension_catalog_document,
};
use support::{Expected, RawNode};

fn value(node: &RawNode) -> ExtensionCatalogPureValue {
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
        items: node.items.iter().map(value).collect(),
        record_kind: node.record_kind.clone(),
        fields: node
            .fields
            .iter()
            .map(|(key, child)| ExtensionCatalogPureField { key: key.clone(), value: value(child) })
            .collect(),
    }
}

#[test]
fn extension_catalog_pure_boundary_matches_the_oracle() {
    support::check_tree("catalog", |root| {
        let document = ExtensionCatalogPureDocument { root: root.map(value) };
        match evaluate_extension_catalog_document(&document) {
            Ok(outcome) => Expected::Outcome {
                status: outcome.status.value().to_owned(),
                record: outcome.item_position,
                field: outcome.field_position,
                bytes: outcome.canonical_bytes,
            },
            Err(error) => Expected::Exception(format!("{}: {}", error.kind.name(), error.message)),
        }
    });
}
