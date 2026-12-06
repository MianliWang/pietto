//! `_identity_data` against the oracle: the expected texts are the oracle's
//! `json.dumps(_identity_data(v), separators=(",", ":"))` for the same handmade identities
//! (Pietto 191f0eed, `oracle/venv-191f0eed`).

use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity, ProjectModuleRowFieldKind,
    ProjectNominalDeclarationIdentity, ProjectSymbolKind, ProjectSymbolNamespace,
};
use pietto_qbir::_project::project_query_block_ir_inspection::_identity_data;
use pyvalue::json::{self, DumpsOptions};

fn dumps(value: &json::Value) -> String {
    let options = DumpsOptions {
        ensure_ascii: true,
        sort_keys: false,
        allow_nan: true,
        compact: true,
    };
    json::dumps(value, &options)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

fn occurrence(
    let_position: Option<i64>,
    table_function: bool,
    unnest_position: Option<i64>,
) -> ProjectDeclarationOccurrenceIdentity {
    let identity = ProjectNominalDeclarationIdentity::new(
        &"main.pietto".into(),
        ProjectSymbolNamespace::Relation,
        ProjectSymbolKind::Query,
        "rés",
    )
    .unwrap();
    ProjectDeclarationOccurrenceIdentity {
        identity: Arc::new(identity),
        module_position: 0,
        declaration_position: 3,
        let_position,
        table_function,
        unnest_position,
    }
}

const NOMINAL: &str = concat!(
    r#"{"module_path":"main.pietto","namespace":"relation","declaration_kind":"query","#,
    r#""declared_name":"r"#,
    "\\u00e9s\"}",
);

#[test]
fn identity_data_matches_the_oracle() {
    let owner = occurrence(Some(1), false, None);
    assert_eq!(dumps(&_identity_data(&*owner.identity).unwrap()), NOMINAL);
    let occurrence_text = format!(
        r#"{{"identity":{NOMINAL},"module_position":0,"declaration_position":3,"let_position":1}}"#
    );
    assert_eq!(dumps(&_identity_data(&owner).unwrap()), occurrence_text);
    let field = ProjectModuleRowFieldIdentity {
        owner: Arc::new(owner),
        kind: ProjectModuleRowFieldKind::RelationOutput,
        field_position: 2,
        name: "x".into(),
    };
    assert_eq!(
        dumps(&_identity_data(&field).unwrap()),
        format!(
            r#"{{"owner":{occurrence_text},"kind":"relation_output","field_position":2,"name":"x"}}"#
        )
    );
    // No let position: the key is left out.
    assert!(
        !dumps(&_identity_data(&occurrence(None, false, None)).unwrap()).contains("let_position")
    );
}

#[test]
fn identity_data_fails_closed_on_unported_locators() {
    for (identity, message) in [
        (
            occurrence(None, true, None),
            "Portable identity has no table-function locator.",
        ),
        (
            occurrence(None, false, Some(0)),
            "Portable identity has no Unnest locator.",
        ),
    ] {
        let error = _identity_data(&identity).unwrap_err();
        assert_eq!(error.kind, pyvalue::PyErrorKind::TypeError);
        assert_eq!(error.message, message);
    }
}
