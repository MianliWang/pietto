//! Guarded compiled roots against the oracle (`tools/compiled/dump_guarded.py`, 91e531ed): each
//! case of Pietto's guard manifest that `prepare_guarded` prepares, exported by the oracle's
//! `build_compiled(artifact, guarded=preparation)`. The recorded description becomes a root here
//! and is prepared again with `prepare_compiled_template`: `emit_compiled`'s guarded
//! branch, the scope check of `verify_compiled_emission`, `prepare_compiled_guarded` and
//! `prepare_guarded_template`. A cell compares the template artifact's class, repr, SQL bytes,
//! requirement/fixed/use counts, the scope's obligation and enforcement counts and the slot count.
//! `PIETTO_COMPILED_GUARDED=<file>` runs a fuller dump.
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.

use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::CompiledEmissionArtifact;
use pietto_exec::_project::project_execution_template::prepare_compiled_template;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PendingGuardScopeOrCompiledPendingGuardScope as Scope,
};
use pietto_project_base::_project::project_compiled_schema::{SchemaError, Value as CompiledValue};
use pietto_project_base::_project::recorded_payload::decode;
use pietto_project_core::_project::model::CompiledProjectInput;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use std::sync::Arc;

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|pair| &pair.1)
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("not an int: {value:?}")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

/// The record's facts of one line, as the dump writes `template`.
fn want(template: &Value) -> String {
    if let Some(error) = get(template, "error") {
        return format!("error {error:?}");
    }
    let count = |key: &str| match get(template, key) {
        Some(Value::Null) | None => "None".to_owned(),
        Some(value) => int(value).to_string(),
    };
    format!(
        "{} {} req {} {} fixed {} uses {} scope {} {} slots {}\n{}",
        s(get(template, "class").expect("class")),
        s(get(template, "repr").expect("repr")),
        count("original_requirements"),
        count("generated_requirements"),
        count("fixed_values"),
        count("parameter_uses"),
        count("obligations"),
        count("enforcement"),
        count("slots"),
        s(get(template, "sql").expect("sql")),
    )
}

/// The same facts of the Rust template.
fn got(line: &Value) -> String {
    let raw = unhex(&s(get(line, "raw").expect("raw")));
    let Some(Value::Array(items)) = get(line, "compatibility") else {
        panic!("compatibility")
    };
    let compatibility: Vec<CompiledValue> = (items.iter())
        .map(|item| match item {
            Value::Int(_) => CompiledValue::Int(int(item)),
            _ => CompiledValue::Str(s(item)),
        })
        .collect();
    let root = match decode(&raw)
        .map_err(SchemaError::from)
        .and_then(|(description, _)| {
            let check = Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
            CompiledProjectInput::new(
                Arc::new(crate::recorded_reliances::relied(description)),
                check,
            )
        }) {
        Ok(root) => root,
        Err(error) => return format!("load {error:?}"),
    };
    let template = match prepare_compiled_template(&root, &compatibility) {
        Ok(template) => template,
        Err(raised) => return format!("error {} {}", raised.class, raised.message),
    };
    let (class, repr) = match &template.artifact {
        Artifact::CompiledGuardedArtifact(a) => ("CompiledGuardedArtifact", a.__repr__()),
        Artifact::CompiledEmissionArtifact(_) => ("CompiledEmissionArtifact", String::new()),
        _ => ("project", String::new()),
    };
    let ArtifactFields::Compiled(base) = template.artifact.fields() else {
        return format!("{class} (not compiled)");
    };
    let (obligations, enforcement) = match template.guarded.as_ref().map(|g| &g.scope) {
        Some(Scope::CompiledPendingGuardScope(scope)) => (
            scope.obligations.len().to_string(),
            scope.enforcement.len().to_string(),
        ),
        Some(Scope::PendingGuardScope(_)) => ("project".to_owned(), "project".to_owned()),
        None => ("None".to_owned(), "None".to_owned()),
    };
    format!(
        "{class} {repr} req {} {} fixed {} uses {} scope {obligations} {enforcement} slots {}\n{}",
        base.original_requirements.len(),
        base.generated_requirements.len(),
        base.fixed_values.len(),
        base.parameter_uses.len(),
        template.slots.len(),
        String::from_utf8_lossy(&base.rendered.sql),
    )
}

#[test]
fn guarded_compiled_roots_match_the_oracle() {
    let path = std::env::var("PIETTO_COMPILED_GUARDED").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/compiled_guarded.jsonl"
        )
        .to_owned()
    });
    let text = std::fs::read_to_string(&path).expect("the dump");
    let (mut cells, mut failures) = (0, Vec::new());
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let line = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let name = format!(
            "{} {}",
            s(get(&line, "name").expect("name")),
            s(get(&line, "target").expect("target"))
        );
        cells += 1;
        let expected = match get(&line, "build") {
            Some(error) => format!("build {error:?}"),
            None => want(get(&line, "template").expect("template")),
        };
        if get(&line, "build").is_some() {
            failures.push(format!(
                "{name}: the oracle refused the export ({expected})"
            ));
            continue;
        }
        let actual = got(&line);
        if actual != expected {
            failures.push(format!("{name}\n  rust:   {actual}\n  oracle: {expected}"));
        }
    }
    eprintln!(
        "guarded compiled roots: {} / {cells} equal",
        cells - failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
