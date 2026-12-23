//! `tests/test_cli_project_explain.py`: `explain --project` (relation columns) reads its
//! configuration once.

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
/// Since PC2.09 every `explain --project` goes to the relation columns builder, whose one read
/// decides: schema version 1 is refused whole after its selection, before any source is read, so
/// without the diagnostics its flat parse would find (`broken.pietto`) or the error of a source
/// it cannot read (`hidden.pietto`), and a schema-4 configuration without `[package]` fails as
/// `check --project` fails.
#[test]
fn test_the_schema_2_decision_and_the_parsed_project_come_from_one_read() {
    for (tag, config, message) in [
        (
            "schema1",
            "schema_version = 1\n[sources]\ninclude = [\"*.pietto\"]\n",
            "explain --project reads a schema version 2 explicit-module project or a schema \
             version 4 package-root project. Use check --project for this schema version 1 \
             project, or set schema_version = 2 and declare the names a file uses from another \
             file with import and export.",
        ),
        (
            "schema4",
            "schema_version = 4\n",
            "Project configuration schema-v4 package activation requires an exact [package] \
             root table.",
        ),
    ] {
        let root = project(tag, config);
        std::fs::write(root.join("broken.pietto"), "query broken:\n    from\n").unwrap();
        // Not UTF-8: reading it would fail on every platform and uid.
        std::fs::write(root.join("bad.pietto"), b"\xff\xfe bad\n").unwrap();
        let hidden = root.join("hidden.pietto");
        std::fs::write(&hidden, SCHEMA2_DECLARATIONS).unwrap();
        #[cfg(unix)] // a POSIX mode 000; the refusal is the same where it does not bind (root)
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hidden, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        let result = build_project_relation_columns(&root, &[]);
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
