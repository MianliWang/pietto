//! `tests/test_execution_api_queries.py` (base `c32efdd`): the rows whose structures only this
//! crate's test kit builds (the guard manifest's recorded preparations).

use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_exec::_project::project_public_execution::accept_bundle;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::ArtifactFields;
use pietto_project_base::_project::project_compiled_schema::{Address, Value as CompiledValue};

use crate::forge::supported;
use crate::forge_l5fp_exec1::forge_l5fp_exec1::common::try_record;

/// tests/test_execution_api_queries.py::test_bundles_with_a_guard_program_or_refinement_are_not_executable_here
///
/// The guarded half: the manifest's `bag_one` (PostgreSQL) preparation, built with its own
/// records, is refused at acceptance (`PIE-R1004` is the public code of that word:
/// pietto-execution's `forge_l5fp_exec1::test_execution_api_queries`
/// `test_a_loaded_bundle_that_cannot_become_a_template_has_the_query_codes` maps the acceptance
/// words). The refinement half replaced `load_compiled` with a root whose policy names a
/// refinement, which no well-formed bundle reaches: `accept_bundle` refuses a policy whose
/// `refinement` is not None (checked over its text, Q2 (a)).
#[test]
fn test_bundles_with_a_guard_program_or_refinement_are_not_executable_here() {
    let prepared = try_record(0).unwrap_or_else(|e| panic!("bag_one: {:?}", e.category));
    let ArtifactFields::Project(base) = prepared.artifact.fields() else {
        panic!("a live artifact")
    };
    let built = build_compiled(
        &base.arena,
        base,
        Some(&prepared),
        None,
        &ExecArtifactPortImpl,
        supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .unwrap_or_else(|e| panic!("build_compiled: {e:?}"));
    let policy = &built
        .root
        .description
        .records()
        .find(|r| r.address == Address::new("policy", 0))
        .expect("policy")
        .clone();
    assert_eq!(
        (
            policy.get("guarded").expect("guarded"),
            policy.get("refinement").expect("refinement")
        ),
        (&CompiledValue::Bool(true), &CompiledValue::None)
    );
    let CompiledValue::Str(compatibility) = built.compatibility.last().expect("compatibility")
    else {
        panic!("the code identity")
    };
    let Err(error) = accept_bundle(
        &built.payload,
        &built.pin,
        &built.producer,
        compatibility,
        &supported(),
    ) else {
        panic!("a guarded bundle was accepted")
    };
    assert_eq!(
        (error.class, error.message.as_str()),
        ("CompiledError", "PUBLIC_BUNDLE_UNSUPPORTED")
    );
    let module = include_str!("../../src/_project/project_public_execution.rs");
    let start = module.find("pub fn accept_bundle").expect("accept_bundle");
    let body = &module[start..start + module[start..].find("\n}\n").expect("end")];
    assert!(
        body.contains("guarded || *policy.get(\"refinement\")")
            && body.contains("!= CompiledValue::None")
            && body.contains("compiled_error(\"PUBLIC_BUNDLE_UNSUPPORTED\")")
    );
}
