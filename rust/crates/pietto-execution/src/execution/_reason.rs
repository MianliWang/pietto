//! Why a saved, recovered or relayed run failed: classified as `execute()` does while the run's
//! route owner is alive, kept in JSON with the end of its attempt, and checked before a reply
//! shows it, for another program can write a workspace.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::sync::Arc;

use crate::execution::_errors::{
    CODES, Failure, Raised, failure, names_source, record_failure, registered, request_failure,
    sink_failure, sqlstate, workspace_failure,
};
use crate::execution::_handle::{_facts, _refusal, record, server_premise, server_word};
use pietto_emit::_project::project_premise_proof::RelationPremises;
use pietto_emit::_project::project_sql_emission_inspection::last_columns;
use pietto_exec::_project::project_execution_template::ExecutionTemplate;
use pietto_exec::_project::project_premise_verification::{
    FailedPremise, PremiseSubject, relied_premises,
};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_jobs::_project::project_job_runtime::Ended;
use pietto_jobs::_project::project_job_store as store;
use pietto_jobs::_project::project_job_workspace::{JobError, Workspace};
use pietto_results::_project::project_result_output::label_of;
use pietto_semantic::generated::time_zones::TIME_ZONES;
use pyvalue::PyStr;
use pyvalue::json::Value as Json;

/// The JSON of a run's failure, for its reply and for the record of its attempt.
pub(crate) fn _classify(ended: &Ended<'_>) -> Option<String> {
    let mut failed = _failed(ended)?;
    if let Some(owner) = ended.owner {
        _vouched(&mut failed, &owner.request().artifact);
    }
    store::utf8(&store::_json(&_written(&failed.raised())).ok()?).ok()
}

/// Keeps of the place of `failure` what [`_read`] gives back for the query of `artifact`: a column
/// that its contract does not state is told by its relation alone.
fn _vouched(failure: &mut Failure, artifact: &Artifact) {
    let (Some(place), Some(word)) = (&failure.premise, &failure.detail) else {
        return;
    };
    let whole = FailedPremise::new(&place.namespace, &place.name, PremiseSubject::Relation);
    failure.premise = [place.clone(), Arc::new(whole)]
        .into_iter()
        .find(|place| _known(place, word, artifact));
}

fn _failed(ended: &Ended<'_>) -> Option<Failure> {
    let raised = matches!(
        ended.error,
        Some(JobError::Raised(_) | JobError::Driver { .. })
    );
    // The seconds of a run can end its acceptance or cancel its owner before the runtime notices.
    let over = ended.deadline
        || !ended.cancelled
            && matches!(
                ended.error.and_then(JobError::category),
                Some("ACCEPTANCE_EXPIRED" | "CONTINUATION_CANCELED")
            );
    Some(match (ended.error.map(Raised::from), ended.owner) {
        // The sink's refusal is the cause also when the deadline ends the wait for it.
        (Some(caught), _) if !raised && caught.text.starts_with("SINK_") => sink_failure(&caught),
        (Some(caught), Some(owner)) if raised => {
            let mut facts = _facts(owner);
            if ended.deadline {
                // The runtime ends an attempt at its deadline by a cancel of its owner.
                facts.deadline = true;
                facts.terminal = None;
            }
            _refusal(
                &caught,
                &facts,
                owner.statement_bound(),
                || server_word(owner, &caught),
                || server_premise(owner, &caught),
            )
        }
        _ if over => failure("PIE-R3001", Some("EXECUTION_DEADLINE"), None, None, None),
        _ if ended.cancelled => failure("PIE-R3009", None, None, None, None),
        (Some(caught), _) if raised => request_failure(&caught, true),
        (Some(caught), _) => workspace_failure(&caught),
        // Nothing was raised, so only a cleanup that is not finished can say why.
        (None, owner) => {
            let outcome = owner?.outcome();
            let (phase, state, kind) = record(outcome.cleanup_failures.first()?);
            record_failure(phase, state, kind, "PIE-R5001")
        }
    })
}

/// `[code, detail, phase, sqlstate, cause, premise, column]`, without what [`_read`] would refuse
/// and without the types of a premise, which no contract can vouch for when they are read back.
fn _written(failure: &Failure) -> Json {
    let text = |text: &str| Json::Str(PyStr::from(text));
    let field = |value: &Option<String>, valid: fn(&str) -> bool| {
        (value.as_deref().filter(|value| valid(value))).map_or(Json::Null, text)
    };
    let premise = failure.premise.as_ref().map_or(Json::Null, |premise| {
        Json::Array(vec![
            text(&premise.namespace),
            text(&premise.name),
            match &premise.subject {
                PremiseSubject::Relation => Json::Null,
                PremiseSubject::Field(field) => text(field),
                PremiseSubject::Key(key) => Json::Array(key.iter().map(|f| text(f)).collect()),
            },
            premise.count.map_or(Json::Null, |n| Json::Int(n.into())),
        ])
    });
    Json::Array(vec![
        text(&failure.code),
        (failure.detail.as_deref())
            .and_then(|detail| detail.split(':').next())
            .filter(|word| _detail(word, &failure.code))
            .map_or(Json::Null, text),
        field(&failure.phase, _phase),
        field(&failure.sqlstate, _sqlstate),
        field(&failure.cause, _cause),
        premise,
        failure.column.as_deref().map_or(Json::Null, text),
    ])
}

/// The failure in `record`, for a reply about `template`'s query. `None` for a text that
/// [`_written`] does not give for that query.
pub(crate) fn _read(record: &str, template: &ExecutionTemplate) -> Option<Failure> {
    let Ok(Json::Array(items)) =
        pyvalue::json_read::loads(&PyStr::from(record), &mut Default::default())
    else {
        return None;
    };
    let [code, detail, phase, state, cause, premise, column] = items.as_slice() else {
        return None;
    };
    fn field(value: &Json, valid: impl Fn(&str) -> bool) -> Option<Option<String>> {
        match value {
            Json::Null => Some(None),
            value => _text(value).filter(|text| valid(text)).map(Some),
        }
    }
    let code = field(code, |code| CODES.iter().any(|(known, _)| *known == code))??;
    let mut failure = failure(
        &code,
        field(detail, |word| _detail(word, &code))?.as_deref(),
        field(phase, _phase)?.as_deref(),
        field(state, _sqlstate)?.as_deref(),
        field(cause, _cause)?.as_deref(),
    );
    if *premise != Json::Null {
        failure
            .detail
            .as_deref()
            .filter(|word| names_source(word))?;
        failure.premise = Some(Arc::new(_premise(premise, template, &failure)?));
    }
    if *column != Json::Null {
        failure.column = match (&*code, failure.detail.as_deref()) {
            ("PIE-R3005", _) => Some(_column(column, template)?),
            ("PIE-R2006", Some("time_zone_missing")) => {
                Some(_text(column).filter(|zone| TIME_ZONES.contains(&&**zone))?)
            }
            _ => return None,
        };
    }
    Some(failure)
}

/// The place that `record` names, where `template`'s query [knows](_known) it, so that only the
/// caller's own names are shown.
fn _premise(
    record: &Json,
    template: &ExecutionTemplate,
    failure: &Failure,
) -> Option<FailedPremise> {
    let Json::Array(items) = record else {
        return None;
    };
    let [namespace, name, subject, count] = items.as_slice() else {
        return None;
    };
    let (namespace, name) = (_text(namespace)?, _text(name)?);
    let subject = match subject {
        Json::Null => PremiseSubject::Relation,
        Json::Array(key) => PremiseSubject::Key(key.iter().map(_text).collect::<Option<_>>()?),
        field => PremiseSubject::Field(_text(field)?),
    };
    let count = match count {
        Json::Null => None,
        Json::Int(n) => Some((n.decimal_unlimited().parse().ok()).filter(|n: &i64| *n >= 0)?),
        _ => return None,
    };
    let place = FailedPremise {
        count,
        ..FailedPremise::new(&namespace, &name, subject)
    };
    _known(&place, failure.detail.as_deref()?, &template.artifact).then_some(place)
}

/// Whether the contract of `artifact`'s query states the names of `place`, the place of a failure
/// with `word`. A field or key that breaks a declared fact is one that the query relies on.
fn _known(place: &FailedPremise, word: &str, artifact: &Artifact) -> bool {
    let stated = |column: Option<&String>| {
        (artifact.fields().sources().iter()).any(|source| {
            (&source.namespace, &source.name) == (&place.namespace, &place.name)
                && column.is_none_or(|column| source.fields.iter().any(|f| f.column == *column))
        })
    };
    let relied = |about: &dyn Fn(&RelationPremises) -> bool| {
        relied_premises(artifact).is_ok_and(|relied| {
            (relied.iter()).any(|known| {
                (&known.namespace, &known.name) == (&place.namespace, &place.name) && about(known)
            })
        })
    };
    let fact = ["source_null_", "source_key_"]
        .iter()
        .any(|fact| word.starts_with(fact));
    match &place.subject {
        PremiseSubject::Relation => stated(None),
        PremiseSubject::Field(column) if fact => relied(&|known| known.non_null.contains(column)),
        PremiseSubject::Field(column) => stated(Some(column)),
        PremiseSubject::Key(key) => {
            fact && relied(&|known| {
                (known.keys.iter()).any(|known| known.iter().map(|field| &field.column).eq(key))
            })
        }
    }
}

/// The label of a result column of `template`'s query.
fn _column(record: &Json, template: &ExecutionTemplate) -> Option<String> {
    let columns = last_columns(&template.artifact.fields().ast());
    _text(record).filter(|label| {
        (columns.iter()).any(|column| label_of(column).is_ok_and(|known| known == label))
    })
}

fn _text(value: &Json) -> Option<String> {
    match value {
        Json::Str(text) => text.as_str().map(str::to_owned),
        _ => None,
    }
}

/// A word that the registry has with `code`, or by its form an `internal_` one. A run's word has no
/// parameter: only the values that a request binds, before a run, and SQLite's codes give one.
fn _detail(word: &str, code: &str) -> bool {
    match word.strip_prefix("internal_") {
        Some(label) => {
            matches!(label.len(), 1..=100)
                && (label.bytes())
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        }
        None => !word.contains(':') && registered(word, code),
    }
}

/// The phases that the route owners write.
const PHASES: &[&str] = &[
    "admission",
    "cancel",
    "cancel_cursor_close",
    "check",
    "completion",
    "consumer",
    "control_close",
    "control_join",
    "execute",
    "finalization",
    "guard",
    "query",
    "read",
    "statement_close",
    "transaction",
];

fn _phase(text: &str) -> bool {
    PHASES.contains(&text)
}

fn _sqlstate(text: &str) -> bool {
    sqlstate(Some(text)).is_some()
}

/// The name of an exception's class.
fn _cause(text: &str) -> bool {
    matches!(text.len(), 1..=100)
        && !text.starts_with(|c: char| c.is_ascii_digit())
        && (text.bytes()).all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Why the earlier run of `operation` failed, where this workspace holds it.
///
/// # Errors
/// The store's; `ATTEMPT_FAILURE` for a record that Pietto did not write for this query.
pub(crate) fn _recorded(
    workspace: &Workspace,
    operation: &str,
    template: &ExecutionTemplate,
) -> Result<Option<Failure>, Box<Raised>> {
    let Some(record) = store::recorded_failure(workspace, operation)? else {
        return Ok(None);
    };
    match _read(&record, template) {
        Some(failure) => Ok(Some(failure)),
        None => Err(JobError::store("ATTEMPT_FAILURE").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::_query::{Template, compile_query};
    use crate::py::Value;
    use pietto_project_base::_project::project_compiled_schema::{
        VERSIONS, Value as CompiledValue,
    };

    /// The template of the example's `query`, whose source declares the key `(id, label)`.
    fn template(query: &str) -> Arc<ExecutionTemplate> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/postgres-project"
        );
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("pietto-reason-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&root).expect("scratch");
        for file in ["pietto.toml", "contract.json"] {
            std::fs::copy(format!("{fixture}/{file}"), root.join(file)).expect("copy");
        }
        let main = std::fs::read_to_string(format!("{fixture}/main.pietto")).expect("main");
        let keyed = main.replace(
            "    label: Text\n",
            "    label: Text\n    pair = unique(id, label)\n",
        );
        assert_ne!(main, keyed);
        std::fs::write(root.join("main.pietto"), keyed + query).expect("main.pietto");
        let s = |text: &str| Value::Str(PyStr::from(text));
        let supported: Vec<CompiledValue> = (VERSIONS.iter())
            .map(|v| CompiledValue::Int(*v))
            .chain([CompiledValue::Str("0".repeat(64))])
            .collect();
        let compiled = compile_query(
            &s(root.to_str().expect("UTF-8")),
            &s("main.pietto"),
            &s("query"),
            &s("asked"),
            &s("postgres"),
            &s("contract.json"),
            &s("preserve"),
            &supported,
        );
        std::fs::remove_dir_all(&root).expect("remove");
        let Template::Live(template) = &compiled.expect("the example compiles")._template else {
            unreachable!("a PostgreSQL query has a live template")
        };
        template.clone()
    }

    const PAIRS: &str = "\nquery asked:\n    from items\n    let other = items\n    inner join other on items.id == other.id and items.label == other.label\n    group by:\n        items.id\n    select:\n        id = items.id\n        n = sum(items.id)\n";

    fn json(failure: &Failure) -> String {
        store::utf8(&store::_json(&_written(failure)).expect("JSON")).expect("UTF-8")
    }

    /// The phases in the sources of the route owners: the text that ends the arguments of what
    /// records a failure, or that a `phase` is set to.
    fn phases_of_the_owners() -> std::collections::BTreeSet<String> {
        let owners = concat!(env!("CARGO_MANIFEST_DIR"), "/../pietto-exec/src/_project");
        let mut found = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(owners).expect("the owners") {
            let path = entry.expect("entry").path();
            let name = path.file_name().and_then(|name| name.to_str());
            if !name.is_some_and(|n| n.starts_with("project_execution") && n.ends_with(".rs")) {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("a source");
            let mut keep = |text: &str| {
                let word = text.split('"').next().expect("a text");
                found.insert(word.to_owned());
            };
            for call in ["failure(", "_failed(", ".fail("] {
                for after in source.split(call).skip(1) {
                    let Some((arguments, text)) = after.split_once('"') else {
                        continue;
                    };
                    if arguments.trim_end().ends_with(',') && !arguments.contains(';') {
                        keep(text);
                    }
                }
            }
            for set in ["phase = \"", "phase: \""] {
                source.split(set).skip(1).for_each(&mut keep);
            }
        }
        found
    }

    /// Every word that a run can give is read back as it was, in every phase that an owner writes;
    /// a parameter is not written.
    #[test]
    fn a_record_is_read_back_as_the_failure_it_was() {
        let template = template(PAIRS);
        let phases = phases_of_the_owners();
        assert_eq!(phases, PHASES.iter().map(|p| (*p).to_owned()).collect());
        let words = (pietto_diag::details::WORDS.iter())
            .flat_map(|word| word.run.iter().map(|code| (*code, word.word)))
            .chain((CODES.iter()).map(|(code, _)| (*code, "internal_attempt_failure")))
            .chain([("PIE-R3001", "source_null_found")]);
        for ((code, word), phase) in words.zip(phases.iter().cycle()) {
            let failure = failure(
                code,
                Some(word),
                Some(phase),
                Some("42P01"),
                Some("UndefinedTable"),
            );
            assert_eq!(_read(&json(&failure), &template), Some(failure));
        }
        let bound = failure(
            "PIE-R1006",
            Some("BINDING_PARAMETER:12:Decimal"),
            None,
            None,
            None,
        );
        assert_eq!(
            json(&bound),
            r#"["PIE-R1006","parameter_value_mismatch",null,null,null,null,null]"#
        );
        let bare = failure("PIE-R3001", None, None, None, None);
        assert_eq!(
            json(&bare),
            r#"["PIE-R3001",null,null,null,null,null,null]"#
        );
        assert_eq!(_read(&json(&bare), &template), Some(bare));
        let mut value = failure("PIE-R3005", Some("result_null_found"), None, None, None);
        value.column = Some("n".to_owned());
        assert_eq!(_read(&json(&value), &template), Some(value));
        for (code, zone, read) in [
            ("PIE-R2006", "Asia/Tokyo", true),
            ("PIE-R2006", "Mars/Base", false),
            ("PIE-R3003", "Asia/Tokyo", false),
        ] {
            let mut missing = failure(code, Some("time_zone_missing"), None, None, None);
            missing.column = Some(zone.to_owned());
            let read = read.then(|| missing.clone());
            assert_eq!(_read(&json(&missing), &template), read, "{code} {zone}");
        }
    }

    /// A premise is shown by the names of the query that relies on it, and by no other query's.
    #[test]
    fn a_premise_is_read_back_only_for_a_query_that_relies_on_it() {
        let relies = template(PAIRS);
        let other = template("\nquery asked:\n    from items\n    select:\n        id\n");
        let premises = relied_premises(&relies.artifact).expect("premises");
        let [items] = premises.as_slice() else {
            panic!("{premises:?}")
        };
        assert_eq!(items.non_null, ["item_id", "item_label"]);
        let key: Vec<String> = (items.keys[0].iter()).map(|f| f.column.clone()).collect();
        assert_eq!(key.len(), 2);
        let failed = |subject, count| {
            let mut failure = failure("PIE-R2007", Some("source_key_duplicate"), None, None, None);
            failure.premise = Some(Arc::new(FailedPremise {
                count,
                ..FailedPremise::new(&items.namespace, &items.name, subject)
            }));
            failure
        };
        for failure in [
            failed(PremiseSubject::Key(key.clone()), Some(3)),
            failed(PremiseSubject::Field("item_label".to_owned()), None),
        ] {
            assert_eq!(_read(&json(&failure), &relies), Some(failure.clone()));
            assert_eq!(_read(&json(&failure), &other), None);
            // Its record of that query tells the relation alone.
            let mut told = failure;
            _vouched(&mut told, &other.artifact);
            assert_eq!(told, failed(PremiseSubject::Relation, None));
        }
        // A stale source is named by any query that reads it.
        let stale = |word: &str, subject| {
            let mut failure = failed(subject, None);
            failure.detail = Some(word.to_owned());
            failure
        };
        let label = || PremiseSubject::Field("item_label".to_owned());
        for failure in [
            stale("source_relation_missing", PremiseSubject::Relation),
            stale("source_column_missing", label()),
            stale("source_column_type_mismatch", label()),
            stale("source_relation_not_admitted", PremiseSubject::Relation),
            stale("source_collation_mismatch", PremiseSubject::Relation),
            stale("source_collation_mismatch", label()),
            failed(PremiseSubject::Relation, None),
        ] {
            assert_eq!(_read(&json(&failure), &other), Some(failure));
        }
        for failure in [
            stale("source_column_missing", PremiseSubject::Key(key.clone())),
            stale(
                "source_column_missing",
                PremiseSubject::Field("secret".to_owned()),
            ),
        ] {
            assert_eq!(_read(&json(&failure), &relies), None);
        }
        for failure in [
            failed(PremiseSubject::Key(key[..1].to_vec()), None),
            failed(PremiseSubject::Field("\u{1b}[31mnote".to_owned()), None),
            failed(PremiseSubject::Key(key), Some(-1)),
        ] {
            assert_eq!(_read(&json(&failure), &relies), None);
        }
    }

    /// Whatever its place, a failure of a source is written so that it is read back: a column that
    /// the contract does not state, such as one of a nondeterministic collation, by its relation.
    #[test]
    fn a_failure_of_a_source_is_not_lost_with_its_place() {
        let template = template(PAIRS);
        let premises = relied_premises(&template.artifact).expect("premises");
        let words = (pietto_diag::details::WORDS.iter())
            .filter(|word| word.run.contains(&"PIE-R2007") && names_source(word.word));
        assert!(words.clone().count() > 20);
        for word in words {
            for (name, subject, kept) in [
                (&*premises[0].name, PremiseSubject::Relation, true),
                ("items", PremiseSubject::Field("email".to_owned()), true),
                ("items", PremiseSubject::Key(vec!["email".to_owned()]), true),
                ("another", PremiseSubject::Relation, false),
            ] {
                let mut found = failure("PIE-R2007", Some(word.word), None, None, None);
                let place = |subject| FailedPremise::new(&premises[0].namespace, name, subject);
                found.premise = Some(Arc::new(place(subject)));
                _vouched(&mut found, &template.artifact);
                let whole = kept.then(|| Arc::new(place(PremiseSubject::Relation)));
                assert_eq!(found.premise, whole, "{}", word.word);
                assert_eq!(_read(&json(&found), &template), Some(found));
            }
        }
    }

    /// A record that another program wrote shows nothing but what Pietto can write.
    #[test]
    fn a_record_that_pietto_does_not_write_is_not_read() {
        let template = template(PAIRS);
        for record in [
            "",
            "{}",
            "[]",
            r#"["PIE-R3001",null,null,null,null,null]"#,
            r#"["PIE-R9999",null,null,null,null,null,null]"#,
            r#"[null,null,null,null,null,null,null]"#,
            r#"["PIE-R3003","row_7_is_secret",null,null,null,null,null]"#,
            r#"["PIE-R3003","internal_/srv/data/user",null,null,null,null,null]"#,
            r#"["PIE-R3003","internal_",null,null,null,null,null]"#,
            r#"["PIE-R3003","engine_call_failed:5",null,null,null,null,null]"#,
            r#"["PIE-R3003","internal_store_busy:give:your:password",null,null,null,null,null]"#,
            r#"["PIE-R3003","query_shape_not_admitted",null,null,null,null,null]"#,
            r#"["PIE-R1002","source_key_duplicate",null,null,null,null,null]"#,
            r#"["PIE-R3001","query_shape_not_admitted",null,null,null,null,null]"#,
            r#"["PIE-R3003",null,"row_seven_is_secret",null,null,null,null]"#,
            r#"["PIE-R3003",null,"read\u001b[31m",null,null,null,null]"#,
            r#"["PIE-R3003",null,null,"22003 ",null,null,null]"#,
            r#"["PIE-R3003",null,null,null,"duplicate key (7)",null,null]"#,
            r#"["PIE-R3003",7,null,null,null,null,null]"#,
            r#"["PIE-R2007","source_null_found",null,null,null,["fixture","items","item_id",true],null]"#,
            r#"["PIE-R2007","source_null_found",null,null,null,["fixture","secrets","item_id",null],null]"#,
            r#"["PIE-R2007",null,null,null,null,["fixture","items","item_id",null],null]"#,
            r#"["PIE-R3001","deadline_limit_exceeded",null,null,null,["fixture","items","item_id",5],null]"#,
            r#"["PIE-R3005",null,null,null,null,null,"secret"]"#,
            r#"["PIE-R3005",null,null,null,null,null,7]"#,
            r#"["PIE-R3003",null,null,null,null,null,"n"]"#,
        ] {
            assert_eq!(_read(record, &template), None, "{record}");
        }
        for record in [
            r#"["PIE-R2007","source_null_found",null,null,null,["fixture","items","item_id",5],null]"#,
            r#"["PIE-R3005",null,null,null,null,null,"n"]"#,
        ] {
            assert!(_read(record, &template).is_some(), "{record}");
        }
    }

    /// What a recoverable run's pages meet has the code that `execute()` gives for it.
    #[test]
    fn a_page_past_a_limit_or_outside_its_contract_has_the_code_of_execute() {
        use crate::execution::_errors::{_PUBLIC_WORDS, RESULT_ERROR, attempt_failure};
        const VALUE_ERROR: (&str, &str) = ("builtins", "ValueError");
        let met = |class, label| {
            let raised = Raised::new(class, label);
            let failure = attempt_failure(&raised, Some("query"), false, true, true, false);
            (failure.code, failure.detail.unwrap_or_default())
        };
        for (page, execute) in [
            ("REFINEMENT_RESOURCE_LIMIT", "EXECUTION_RESOURCE_LIMIT"),
            ("REFINEMENT_BATCH_LIMIT", "LIMIT"),
            ("REFINEMENT_COORDINATE_DOMAIN", "VALUE_DOMAIN"),
            ("REFINEMENT_METADATA", "EXECUTION_METADATA"),
            ("REFINEMENT_NULL_COORDINATE", "NULL"),
        ] {
            assert_eq!(met(VALUE_ERROR, page), met(RESULT_ERROR, execute), "{page}");
        }
        assert_eq!(met(VALUE_ERROR, "REFINEMENT_CARRIER").0, "PIE-R3005");
        // A form that recovery does not read: MySQL's refuses it only at its first page.
        let form = ("PIE-R1004", "refinement_sql_not_admitted");
        let (code, word) = met(VALUE_ERROR, "REFINEMENT_NATIVE_SQL");
        assert_eq!((code.as_str(), word.as_str()), form);
        for (label, _) in (_PUBLIC_WORDS.iter()).filter(|(l, _)| l.starts_with("REFINEMENT_")) {
            let (code, word) = met(VALUE_ERROR, label);
            assert!(registered(&word, &code), "{label}: {code} {word}");
        }
    }

    /// The driver's error reaches the classification with all that `execute()` reads of it.
    #[test]
    fn a_limit_of_the_server_has_the_word_of_execute() {
        use crate::execution::_errors::attempt_failure;
        use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
        for (module, class, state, text, word) in [
            (
                "mysql.connector.errors",
                "ProgrammingError",
                Some("42000"),
                "1104 (42000): The SELECT would examine more than MAX_JOIN_SIZE rows",
                "join_size_limit_exceeded",
            ),
            (
                "mysql.connector.errors",
                "ReadTimeoutError",
                None,
                "3024: The Read Operation timed out.",
                "read_wait_limit_exceeded",
            ),
            (
                "psycopg.errors",
                "ConfigurationLimitExceeded",
                Some("53400"),
                "temporary file size exceeds temp_file_limit (1kB)",
                "temporary_space_limit_exceeded",
            ),
        ] {
            let error = JobError::Driver {
                module,
                sqlstate: state.map(str::to_owned),
                error: PlanRaised::new(class, text),
            };
            let raised = Raised::from(&error);
            let failure = attempt_failure(&raised, Some("query"), false, true, true, false);
            assert_eq!(failure.detail.as_deref(), Some(word));
        }
    }

    /// The text of a driver, server or file system is never written, nor a class that is no name.
    #[test]
    fn a_reason_holds_no_text_of_what_was_raised() {
        use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
        const SECRET: &str = "Key (id)=(7) already exists at /srv/data/user, password pw";
        let classified = |error: Option<&JobError>, deadline| {
            _classify(&Ended {
                error,
                owner: None,
                deadline,
                cancelled: false,
            })
            .expect("a reason")
        };
        let ended = |error: JobError| classified(Some(&error), false);
        let driver = |class| JobError::Driver {
            module: "psycopg.errors",
            sqlstate: Some("23505".to_owned()),
            error: PlanRaised::new(class, SECRET),
        };
        for (error, code) in [
            (driver("UniqueViolation"), "PIE-R1999"),
            (driver(SECRET), "PIE-R1999"),
            (
                JobError::Raised(PlanRaised::new("RuntimeError", SECRET)),
                "PIE-R1999",
            ),
            (JobError::store(SECRET), "PIE-R1009"),
            (JobError::Os(std::io::Error::other(SECRET)), "PIE-R1009"),
            (JobError::store("SINK_BUDGET"), "PIE-R1002"),
        ] {
            let record = ended(error);
            assert!(record.starts_with(&format!("[\"{code}\",")), "{record}");
            assert!(
                !record.contains("already") && !record.contains("srv"),
                "{record}"
            );
        }
        for (label, word) in [
            (
                "EXTRACTION_QUALIFICATION_CHANGED",
                "recovery_source_mismatch",
            ),
            ("RECONCILIATION_EXTENT", "recovery_source_mismatch"),
            ("RECONCILIATION_MISMATCH", "recovery_source_mismatch"),
            ("RECONCILIATION_PREMATURE_END", "recovery_source_mismatch"),
            ("WORKSPACE_BUDGET", "workspace_budget_limit_exceeded"),
        ] {
            assert_eq!(
                ended(JobError::store(label)),
                format!(r#"["PIE-R1009","{word}",null,null,"JobStoreError",null,null]"#)
            );
        }
        // A sink that refuses a row is the cause also when the deadline ends the wait for it, and
        // the workspace is not.
        assert_eq!(
            classified(Some(&JobError::store("SINK_BUSY")), true),
            r#"["PIE-R1002","sink_in_use_conflict",null,null,"JobStoreError",null,null]"#
        );
        // The end of the seconds is one reason, whether the runtime or the run notices it first.
        for label in ["ACCEPTANCE_EXPIRED", "CONTINUATION_CANCELED"] {
            for noticed in [true, false] {
                assert_eq!(
                    classified(Some(&JobError::store(label)), noticed),
                    classified(None, true)
                );
            }
        }
        assert_eq!(
            classified(None, true),
            r#"["PIE-R3001","deadline_limit_exceeded",null,null,null,null,null]"#
        );
    }
}
