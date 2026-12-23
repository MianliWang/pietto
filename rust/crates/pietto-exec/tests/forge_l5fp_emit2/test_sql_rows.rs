//! `tests/test_sql_rows.py`'s inject row whose refusals sit in compiled replay: emission and
//! live verification forced past their Float folds (`forge-hooks`, Python's `_folding`).

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission::EmissionArtifact;
use pietto_emit::_project::project_sql_emission_contract::{Blocker, PreparedEmission};
use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema::SchemaError;
use pyvalue::json::Value;

use crate::forge::supported;
use crate::forge_l5fp_emit2::forge_l5fp_emit2::common::{cases, document, emit, field, text};

type Blockers =
    fn(&Ast, &Arc<PreparedEmission>, Option<&dyn Fn(&PreparedEmission)>) -> Vec<Arc<Blocker>>;

/// `numeric_blockers(outcome)`: (code, detail, line, column) of each public blocker.
fn numeric_blockers(document: &Value) -> Vec<(String, String, String, String)> {
    let Value::Array(blockers) = field(document, "blockers") else {
        panic!("blockers")
    };
    let int = |value: &Value| match value {
        Value::Int(value) => value.decimal_unlimited(),
        other => panic!("not an int: {other:?}"),
    };
    (blockers.iter())
        .map(|blocker| {
            let location = field(blocker, "location");
            (
                text(field(blocker, "code")),
                text(field(field(blocker, "subject"), "detail")),
                int(field(location, "line")),
                int(field(location, "column")),
            )
        })
        .collect()
}

/// A compiled refusal's text (`str(exc)`), after the class of a raised Python exception.
fn message(error: &SchemaError) -> String {
    match error {
        SchemaError::Compiled(error) => error.0.clone(),
        SchemaError::Python(class) => (*class).to_owned(),
        SchemaError::Raised(class, message) => format!("{class}: {message}"),
    }
}

/// tests/test_sql_rows.py::test_a_float_literal_product_that_rounds_to_zero_is_refused
///
/// The observation export, pure boundary and public decoder halves are test-side helpers and
/// retire with them (09:18Z harness-helper class).
#[test]
fn test_a_float_literal_product_that_rounds_to_zero_is_refused() {
    let all = cases(
        "test_sql_rows",
        "test_a_float_literal_product_that_rounds_to_zero_is_refused",
    );
    assert_eq!(all.len(), 8);
    let check = || Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    for (id, calls) in &all {
        let refused = emit(&calls[0]);
        assert_eq!(
            numeric_blockers(&document(&refused)),
            [(
                "PIE-B1002".to_owned(),
                "float_result_out_of_range".to_owned(),
                "13".to_owned(),
                "9".to_owned()
            )],
            "{id}"
        );
        let (forged, built) = {
            let _rows = patch::<fn()>("rows.resolved_binary_realization", || {});
            let _verification = patch::<fn()>("verification.resolved_row_realization", || {});
            let forged = emit(&calls[1]);
            assert_eq!(forged.status, "VERIFIED", "{id}: {:?}", forged.blockers);
            let base = (forged.artifact.as_ref())
                .and_then(|artifact| artifact.base())
                .expect("an exact artifact");
            let built = build_compiled(
                &base.arena,
                base,
                None,
                None,
                &ExecArtifactPortImpl,
                supported(),
                check(),
            )
            .unwrap_or_else(|_| panic!("{id}: build_compiled"));
            (forged, built)
        };
        let live: Arc<dyn EmissionArtifact> = forged.artifact.clone().expect("an artifact");
        let base = (forged.artifact.as_ref())
            .and_then(|artifact| artifact.base())
            .expect("an exact artifact");
        {
            let _bypass = patch::<Blockers>("verification.emission_blockers", |_, _, _| Vec::new());
            assert_eq!(
                verify_project_sql_emission(&live, &base.request).issues,
                ["plan_ast_correspondence"],
                "{id}"
            );
        }
        let loaded = load_compiled(
            &built.payload,
            &built.pin,
            &built.producer,
            &built.compatibility,
            &supported(),
            check(),
            &ExecArtifactPortImpl,
        )
        .unwrap_or_else(|_| panic!("{id}: load_compiled"));
        let fixed: Vec<PyValue> = (base.fixed_values.iter())
            .map(|item| (&item.value).into())
            .collect();
        let refusal = |id: &str| {
            let Err(error) = emit_compiled(&loaded, &fixed, None, &ExecArtifactPortImpl) else {
                panic!("{id}: emit_compiled did not refuse")
            };
            message(&error)
        };
        let physical = refusal(id);
        assert!(
            physical.contains("COMPILED_PHYSICAL_DOMAIN"),
            "{id}: {physical}"
        );
        // Compiled replay's own law (plain verification's `resolved_row_realization`).
        let _rows = patch::<fn()>("rows.resolved_binary_realization", || {});
        assert_eq!(
            refusal(id),
            "ValueError: float result outside finite range",
            "{id}"
        );
    }
}
