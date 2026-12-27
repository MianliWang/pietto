//! PostgreSQL projects for the two project exporters.
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(super) fn scratch() -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("dbt_export_{}_{call}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("scratch");
    root
}

pub(super) fn fixture(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/dbt_export")
        .join(path)
}

pub(super) const SHAPE: &str = "shape Row:\n    id: Int\n    name: Text\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"app.items\")\n";
pub(super) const INT8: &str = r#"{"storage":{"kind":"pg_int8"},"nullable":false,"domain":{"kind":"int_range","min":"1","max":"1000"}}"#;
pub(super) const TEXT: &str = r#"{"storage":{"kind":"pg_text"},"nullable":false,"domain":{"kind":"text","max_characters":64,"encoding":"UTF8","collation":"C","padding":"NO PAD"}}"#;

/// A contract source entry: `fields` are `(field, column, representation)`.
pub(super) fn source(
    module: &str,
    name: &str,
    relation: (&str, &str),
    fields: &[(&str, &str, &str)],
) -> String {
    let fields: Vec<String> = (fields.iter().enumerate())
        .map(|(ordinal, (field, column, representation))| {
            format!(r#"{{"ordinal":{ordinal},"name":"{field}","column":"{column}","representation":{representation}}}"#)
        })
        .collect();
    format!(
        r#"{{"selector":{{"module":"{module}","kind":"source","name":"{name}"}},"relation":{{"namespace":"{}","name":"{}"}},"scan":"relation_rows","fields":[{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}]}}"#,
        relation.0,
        relation.1,
        fields.join(",")
    )
}

/// `rows` of `module` on `namespace.relation`, its `id` and `name` in columns `id` and `name`.
pub(super) fn rows(module: &str, relation: (&str, &str)) -> String {
    source(
        module,
        "rows",
        relation,
        &[("id", "id", INT8), ("name", "name", TEXT)],
    )
}

/// Lays out a schema-2 project of `modules` with its PostgreSQL contract.
pub(super) fn project(modules: &[(&str, String)], sources: &[String]) -> PathBuf {
    let root = scratch();
    let config = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";
    std::fs::write(root.join("pietto.toml"), config).expect("config");
    for (path, body) in modules {
        std::fs::write(root.join(path), body).expect("module");
    }
    let contract = format!(
        r#"{{"format":"pietto.emission-contract.v1","target":{{"family":"postgres","release":"18.6"}},"sources":[{}],"environment":[{{"key":"client_encoding","scope":"statement","value":"UTF8"}},{{"key":"operator_environment","scope":"statement","value":"builtin_only"}},{{"key":"identifier_case","scope":"statement","value":"quoted_exact"}},{{"key":"parameter_protocol","scope":"statement","value":"postgres_extended"}}]}}"#,
        sources.join(",")
    );
    std::fs::write(root.join("contract.json"), contract).expect("contract");
    root
}

/// One module `m.pietto`: the `rows` source and `body`.
pub(super) fn module(body: &str) -> Vec<(&'static str, String)> {
    vec![("m.pietto", format!("{SHAPE}\n{body}"))]
}

/// `m.pietto`, whose `report` and `counts` read a table and a source of `upstream`, which also
/// declares a check block.
pub(super) fn two_modules(upstream: &str) -> (Vec<(&str, String)>, Vec<String>) {
    let base = format!(
        "{SHAPE}\nexport (source rows, table kept)\n\ntable kept:\n    from rows\n    where id > 1\n    select id, name\n\ncheck positive:\n    from rows\n    ensure id > 0\n"
    );
    let reader = format!(
        "from \"{upstream}\" import (source rows, table kept)\n
query report:
    from kept
    where id != 5
    select:
        shown = name
        both = id + id
        place = row_number() window(partition by name order by id, name)
        fixed = 1

query counts:
    from rows
    group by name
    select label = name, total = sum(id)
"
    );
    let modules = vec![(upstream, base), ("m.pietto", reader)];
    (modules, vec![rows(upstream, ITEMS)])
}

/// `m.pietto`, whose `joined` relies on a key of its source and on a check of `checks`, a module
/// that no text it reads names.
pub(super) fn covered_modules(checks: &str) -> (Vec<(&str, String)>, Vec<String>) {
    let shape = SHAPE.replace(
        "    name: Text\n",
        "    name: Text\n    row_key = unique(id)\n",
    );
    let base = format!(
        "{shape}\nrelationship Same(a: Row, b: Row):\n    a.id == b.id\n\nexport (source rows, relationship Same)\n"
    );
    let import = "from \"base.pietto\" import (source rows, relationship Same)\n";
    let check = "check matched:\n    from rows\n    ensure any(Same(rows, r) for r in rows)\n";
    let joined = "query joined:\n    let other = rows\n    from rows\n    inner join other on Same(rows, other)\n    select total = sum(rows.id)\n";
    let modules = vec![
        ("base.pietto", base),
        (checks, format!("{import}\n{check}")),
        ("m.pietto", format!("{import}\n{joined}")),
    ];
    (modules, vec![rows("base.pietto", ITEMS)])
}

pub(super) const ITEMS: (&str, &str) = ("app", "items");
