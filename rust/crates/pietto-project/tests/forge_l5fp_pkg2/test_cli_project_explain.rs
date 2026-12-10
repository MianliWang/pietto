//! `tests/test_cli_project_explain.py`: the schema 2 route of `explain --project` (relation
//! columns) reads its configuration once.

use std::path::PathBuf;

use pietto_project::_project_explain::relation_columns::{
    build_project_relation_columns, serialize_project_relation_columns,
};

const SCHEMA2_DECLARATIONS: &str = "enum Status:\n    open\n    closed\nshape Order:\n    id: Int\n    \
     customer_id: Int\n    note: Text | None\n    status: Status\nsource orders: Order = \
     postgres.table(\"orders\")\n";

fn project(tag: &str, config: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("l5fp-pkg2-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("pietto.toml"), config).unwrap();
    std::fs::write(root.join("main.pietto"), SCHEMA2_DECLARATIONS).unwrap();
    root
}

/// tests/test_cli_project_explain.py::test_the_schema_2_decision_and_the_parsed_project_come_from_one_read
///
/// Inject row (INDEX §4, route (a)): Python rewrites `pietto.toml` right after the CLI's
/// routing read (a monkeypatched `load_project_config`), so the pinned parse of the relation
/// columns builder reads the rewritten file; the Rust CLI has no seam between the two reads.
/// The stage test hands the builder the rewritten configuration itself (the schema 2 decision
/// already taken), over the same cases, and compares the document with 0.2.3's bytes.
#[test]
fn test_the_schema_2_decision_and_the_parsed_project_come_from_one_read() {
    for (tag, rewritten, message) in [
        (
            "schema1",
            "schema_version = 1\n[sources]\ninclude = [\"*.pietto\"]\n",
            "Project configuration changed while explain --project read it.",
        ),
        (
            "schema4",
            "schema_version = 4\n",
            "Project configuration schema-v4 package activation requires an exact [package] \
             root table.",
        ),
    ] {
        let root = project(tag, rewritten);
        let result = build_project_relation_columns(&root);
        assert_eq!(result.exit_code, 2);
        assert_eq!(
            String::from_utf8(serialize_project_relation_columns(&result)).unwrap(),
            format!(
                "{{\"cli_errors\":[{{\"kind\":\"config_schema\",\"message\":\"{message}\",\
                 \"path\":\"pietto.toml\"}}],\"diagnostics\":[],\"format\":\
                 \"pietto.project-relation-columns.v1\",\"ok\":false,\"relations\":null}}\n"
            )
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
