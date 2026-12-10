//! `tests/test_cli_project_explain.py`: the v1 route of `explain --project` refuses a
//! configuration rewritten to schema 2 after routing.

use pietto_explain::_project_explain::model::ProjectExplainFormat;
use pietto_explain::_project_explain::runtime_builder::{
    _build_project_explain_runtime, ProjectExplainRuntimeOutcome,
};
use pietto_package::py::StrOrPath;

use crate::forge;
use crate::forge_l5fp_pkg2::common::FRAMES;

/// tests/test_cli_project_explain.py::test_a_configuration_rewritten_to_schema_2_after_routing_is_refused
///
/// Inject row (INDEX §4, route (a)): Python routes a schema 1 configuration to the Project
/// Explain runtime and rewrites it to schema 2 right after the routing read (a monkeypatched
/// `load_project_config`); the Rust CLI has no seam between the two reads. The stage test hands
/// the runtime the rewritten schema 2 configuration itself (the v1 route already taken): its
/// one diagnostic is `config_schema` "Project configuration changed while explain --project
/// read it.", in a v1 envelope with no payload (exit 2: a usage or resource error).
#[test]
fn test_a_configuration_rewritten_to_schema_2_after_routing_is_refused() {
    let root = forge::temp_dir("rewritten-schema2");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .unwrap();
    std::fs::write(root.join("main.pietto"), forge::SOURCE).unwrap();
    let result = _build_project_explain_runtime(&StrOrPath::Path(root), FRAMES).unwrap();
    assert_eq!(
        result.outcome,
        ProjectExplainRuntimeOutcome::UsageOrResourceError
    );
    assert_eq!(
        result.envelope.format,
        ProjectExplainFormat::ProjectExplainV1
    );
    assert!(result.envelope.payload.is_none());
    assert_eq!(
        result
            .envelope
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.code.as_str(), diagnostic.message.as_str()))
            .collect::<Vec<_>>(),
        [(
            "config_schema",
            "Project configuration changed while explain --project read it."
        )]
    );
}
