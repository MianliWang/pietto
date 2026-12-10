//! Differential test of `_project::extension_catalog_inspection_pure_boundary` against the oracle's dump.

use crate::support;

use pietto_observe::_project::extension_catalog_inspection_pure_boundary::{
    ExtensionCatalogInspectionPureDocument, ExtensionCatalogInspectionPureTag, ExtensionCatalogInspectionPureValue,
    evaluate_extension_catalog_inspection_document,
};
use support::{Expected, RawNode};

fn value(node: &RawNode) -> ExtensionCatalogInspectionPureValue {
    assert!(node.record_kind.is_none() && node.fields.is_empty(), "inspection values carry no record parts");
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
        items: node.items.iter().map(value).collect(),
    }
}

#[test]
fn extension_catalog_inspection_pure_boundary_matches_the_oracle() {
    support::check_tree("inspection", |root| {
        let document = ExtensionCatalogInspectionPureDocument { root: root.map(value) };
        match evaluate_extension_catalog_inspection_document(&document) {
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
