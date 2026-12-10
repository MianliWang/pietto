//! Mirror of `pietto._project.project_compiled_loading` (`src/pietto/_project/project_compiled_loading.py`, 132 lines; Pietto 191f0eed).
//!
//! `owner_versions`, `semantic_build_identity` and `supported_compatibility` (py 18-81) are not
//! here: `supported_compatibility()` is the composition root's context value (crate-dag 4.2),
//! which every caller takes as `supported` (`pietto-native` passes the shell's). A native
//! install's code identity is its build-time digest (lead ruling R-W9-33, blueprint 3.7):
//! `pietto-native`'s build script computes it, `pietto-execution`'s `execution::_identity`
//! checks the loaded extension and its marker against the RECORD on every call.
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_paired as pairing;
use pietto_project_base::_project::project_compiled_schema::{
    CompiledError, SchemaError, Value, content_pin, decode,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::ports::DescriptionCheck;

use crate::_project::project_compiled_lowering::emit_compiled;
use crate::ports::ExecArtifactPort;

/// py: `_project/project_compiled_loading.py:84`. Load only these bytes: there is no auto-pin,
/// path search or old-state input. `supported` is `supported_compatibility()`, a context value
/// of the composition root (crate-dag 4.2: the code identity is a build-time digest, blueprint
/// 3.7); `check` is the root's `DescriptionCheck` port, `exec` the execution port a paired form's
/// `emit_compiled` uses.
///
/// # Errors
/// `COMPILED_HANDOFF`, `COMPILED_CONTENT_PIN`, the decoder's and `verify_description`'s errors,
/// or `COMPILED_COMPATIBILITY`.
pub fn load_compiled(
    raw: &[u8],
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[Value],
    supported: &[Value],
    check: Arc<dyn DescriptionCheck>,
    exec: &impl ExecArtifactPort,
) -> Result<Arc<CompiledProjectInput>, SchemaError> {
    #[cfg(feature = "forge-hooks")]
    let _caller =
        pietto_project_core::_project::forge_hooks::frame("project_compiled_loading.load_compiled");
    // The exact-type checks of Python are the Rust types.
    if expected_pin.len() != 64
        || !expected_pin
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        || accepted_producer.is_empty()
    {
        return Err(CompiledError::new("COMPILED_HANDOFF").into());
    }
    if content_pin(raw)? != expected_pin {
        return Err(CompiledError::new("COMPILED_CONTENT_PIN").into());
    }
    let description = Arc::new(decode(raw)?);
    if description.compatibility != accepted_compatibility
        || accepted_compatibility != supported
        || description.producer != accepted_producer
    {
        return Err(CompiledError::new("COMPILED_COMPATIBILITY").into());
    }
    let load = || {
        CompiledProjectInput::new(
            description.clone(),
            expected_pin.to_owned(),
            accepted_producer.to_owned(),
            accepted_compatibility.to_vec(),
            check.clone(),
        )
    };
    let records = description
        .records()
        .map(|r| (r.address.clone(), r.clone()))
        .collect();
    let Some(form) = pairing::compiled_form(&records) else {
        return load();
    };
    // Rule two: records of a paired form that another check refuses, or whose SQL is not the
    // form's, load as before Wave A, so they keep main's refusal here or, where main refuses
    // them later, in `emit_compiled`. Python's `except Exception` is every `Err` here.
    if let Ok(root) = load()
        && let Ok((artifact, _)) = emit_compiled(&root, &[], None, exec)
        && std::str::from_utf8(&artifact.rendered.sql).is_ok_and(|sql| pairing::sql_form(sql, form))
    {
        return Ok(root);
    }
    pairing::closed(load)
}
