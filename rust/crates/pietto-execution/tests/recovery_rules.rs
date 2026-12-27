//! What recovery does about each rule that keeps rows right on a server: the table of one program
//! for each rule that `tests/test_execution_compiled_families.py` reads too. The emitted SQL holds
//! the rule's mark, and R2's page either has its own form or the query is refused before a
//! connection. A rule that the emitter gets and the pages do not know fails here.
use std::sync::Arc;

use pietto_exec::_project::project_execution_template::bind_values;
use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, prepare_live_refinement};
use pietto_exec::_project::project_refinement_rendering::render;
use pietto_exec::_project::project_refinement_verification::{page_syntax, verify_native};
use pietto_exec::py::ArtifactFields;
use pietto_execution::execution::_errors::request_failure;
use pietto_execution::execution::_query::{CompiledQuery, Template, compile_query};
use pietto_execution::py::Value;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value as Json, dumps};

const TABLE: &str = include_str!("fixtures/recovery_rules.json");

fn member<'a>(value: &'a Json, name: &str) -> Option<&'a Json> {
    let Json::Object(items) = value else {
        panic!("an object with {name}")
    };
    let named = |key: &Key| matches!(key, Key::Str(key) if key.as_str() == Some(name));
    items.iter().find(|(key, _)| named(key)).map(|(_, v)| v)
}

fn text<'a>(value: &'a Json, name: &str) -> Option<&'a str> {
    member(value, name).map(|value| match value {
        Json::Str(text) => text.as_str().expect("UTF-8"),
        _ => panic!("{name} is no text"),
    })
}

fn supported() -> Vec<CompiledValue> {
    (VERSIONS.iter())
        .map(|version| CompiledValue::Int(*version))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect()
}

fn compiled(root: &std::path::Path, dialect: &str) -> Arc<CompiledQuery> {
    let word = |text: &str| Value::Str(PyStr::from(text));
    compile_query(
        &word(root.to_str().expect("UTF-8")),
        &word("main.pietto"),
        &word("query"),
        &word("q"),
        &word(dialect),
        &word("contract.json"),
        &word("preserve"),
        &supported(),
    )
    .unwrap_or_else(|_| panic!("{dialect} emits the program"))
}

/// The project of `program` over the table's module and contract.
fn write(table: &Json, directory: &std::path::Path, dialect: &str, program: &str) {
    std::fs::create_dir_all(directory).expect("a directory");
    let contract = member(member(table, "contracts").expect("contracts"), dialect);
    let contract = dumps(contract.expect(dialect), &DumpsOptions::default());
    let module = text(table, "module").expect("module");
    for (name, content) in [
        (
            "pietto.toml",
            "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
        ),
        (
            "contract.json",
            contract.expect("JSON").as_str().expect("UTF-8"),
        ),
        (
            "main.pietto",
            &(module.replace("{target}", dialect) + program),
        ),
    ] {
        std::fs::write(directory.join(name), content).expect("a file");
    }
}

/// The emitted SQL and the SQL of the first page, or the word that refuses recovery.
fn recovered(root: &std::path::Path, dialect: &str) -> (String, Result<String, String>) {
    let query = compiled(root, dialect);
    let Template::Live(template) = &query._template else {
        panic!("a compiled query has a live template")
    };
    let binding = bind_values(template, &[], None).expect("a query without parameters binds");
    let fields = binding.artifact.fields();
    let emitted = match fields {
        ArtifactFields::Project(a) => &a.rendered,
        ArtifactFields::Compiled(a) => &a.rendered,
    };
    let sources: Vec<R2SourceInput> = (fields.sources().iter())
        .map(|source| R2SourceInput {
            namespace: source.namespace.clone(),
            name: source.name.clone(),
            provider: "p".to_owned(),
            version: "1".to_owned(),
            revision: "r1".to_owned(),
            registry_namespace: "app".to_owned(),
            registry_name: "registry".to_owned(),
            definition: "SELECT 1".to_owned(),
            token_columns: vec!["part".to_owned(), "line".to_owned()],
            role: "reader".to_owned(),
            provider_guarantee: "exact".to_owned(),
        })
        .collect();
    let page = || -> Result<String, Raised> {
        let (origin, main) = (&query._origin, query._main_emits);
        let live = prepare_live_refinement(origin, template, main, &binding, &sources)?;
        let value = &live.refinement;
        let (statement, controls) = page_syntax(value, None, 10)?;
        let native = render(&Arc::new(statement), &value.original, &controls, None, None)?;
        verify_native(&native, value, None, Some(10), None)?;
        Ok(String::from_utf8(native.sql).expect("UTF-8"))
    };
    let word = |raised: Raised| request_failure(&(&raised).into(), true).detail;
    let page = page().map_err(|raised| word(raised).unwrap_or_default());
    (String::from_utf8(emitted.sql.clone()).expect("UTF-8"), page)
}

#[test]
fn recovery_answers_each_rule_that_keeps_rows_right() {
    let table = pyvalue::json_read::loads(&PyStr::from(TABLE), &mut Default::default());
    let table = table.expect("JSON");
    let Some(Json::Array(rules)) = member(&table, "rules") else {
        panic!("rules")
    };
    let root = std::env::temp_dir().join(format!("pietto-recovery-rules-{}", std::process::id()));
    let mut wrong = Vec::new();
    for (number, rule) in rules.iter().enumerate() {
        for dialect in ["mysql", "postgres"] {
            let Some(want) = member(rule, dialect) else {
                continue;
            };
            let directory = root.join(format!("{number}-{dialect}"));
            let program = text(rule, "program").expect("program");
            write(&table, &directory, dialect, program);
            let (emitted, page) = recovered(&directory, dialect);
            let holds = emitted.contains(text(want, "emitted").expect("emitted"))
                && match (text(want, "page"), &page) {
                    (Some(mark), Ok(page)) => page.contains(mark),
                    (None, Err(word)) => text(want, "refused") == Some(word),
                    _ => false,
                };
            if !holds {
                let rule = text(rule, "rule").expect("rule");
                wrong.push(format!(
                    "{rule} ({dialect}): {emitted}\n  recovery: {page:?}"
                ));
            }
        }
    }
    std::fs::remove_dir_all(&root).expect("removed");
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// What a saved run and a sink record of a result that holds a `Duration` and an `Instant`: the
/// digest of its contract, which `layout` holds, and the names and types of its columns.
#[cfg(unix)]
#[test]
fn a_saved_result_names_durations_and_instants() {
    use pietto_exec::_project::project_execution::compiled_output;
    use pietto_jobs::_project::project_job_delivery::layout;

    let table = pyvalue::json_read::loads(&PyStr::from(TABLE), &mut Default::default());
    let table = table.expect("JSON");
    let root = std::env::temp_dir().join(format!("pietto-saved-times-{}", std::process::id()));
    for dialect in ["mysql", "postgres"] {
        let directory = root.join(dialect);
        let program = "query q:\n    from t\n    select id, i, v = hours(a)\n";
        write(&table, &directory, dialect, program);
        let query = compiled(&directory, dialect);
        let template = query.bundled().unwrap_or_else(|_| panic!("a bundle"));
        let binding = bind_values(template, &[], None).expect("a query without parameters binds");
        let (output, ..) = compiled_output(&binding, &supported()).expect("an output");
        let layout = layout(&output, None).expect("a layout");
        for field in [
            r#"[1,"i","builtin","Instant","nullable",null]"#,
            r#"[2,"v","builtin","Duration","nullable",null]"#,
        ] {
            assert!(layout.contains(field), "{dialect}: {layout}");
        }
    }
    std::fs::remove_dir_all(&root).expect("removed");
}
