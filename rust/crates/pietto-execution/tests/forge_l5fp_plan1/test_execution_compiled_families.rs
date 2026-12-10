//! `tests/test_execution_compiled_families.py` rows whose forged bundle is refused by the replay
//! and by the public `load_bundle` (`PIE-R1004`/`PIE-R1008` with the replay's detail).

use pietto_execution::execution::_query::load_bundle;
use pietto_execution::py::Value;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pyvalue::PyStr;

use crate::forge_l5fp_plan1::hooks::{Guard, hooked, none};
use crate::forge_l5fp_plan1::lane::text;
use crate::forge_l5fp_plan1::replay::{replayed, stub_statuses};

/// `load_bundle(payload, expected_pin=..., accepted_producer=..., accepted_compatibility=...)`.
fn bundle(
    raw: &[u8],
    pin: &str,
    producer: &str,
    compatibility: &str,
    supported: &[CompiledValue],
) -> Result<(), (String, String)> {
    let text = |s: &str| Value::Str(PyStr::from(s));
    load_bundle(
        &Value::Bytes(raw.to_vec()),
        &text(pin),
        &text(producer),
        &text(compatibility),
        supported,
    )
    .map(|_| ())
    .map_err(|e| {
        (
            e.failure.code.clone(),
            e.failure.detail.clone().unwrap_or_default(),
        )
    })
}

/// tests/test_execution_compiled_families.py::test_a_compiled_aggregate_argument_keeps_the_source_law
#[test]
fn test_a_compiled_aggregate_argument_keeps_the_source_law() {
    replayed(
        "test_a_compiled_aggregate_argument_keeps_the_source_law",
        Some(&bundle),
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_count_of_none_under_and_or_or_is_refused
#[test]
fn test_a_compiled_count_of_none_under_and_or_or_is_refused() {
    replayed(
        "test_a_compiled_count_of_none_under_and_or_or_is_refused",
        Some(&bundle),
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_let_name_is_a_field_only_for_min_and_max
#[test]
fn test_a_compiled_let_name_is_a_field_only_for_min_and_max() {
    replayed(
        "test_a_compiled_let_name_is_a_field_only_for_min_and_max",
        Some(&bundle),
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_read_of_a_computed_let_port_inside_an_argument_loads
#[test]
fn test_a_compiled_read_of_a_computed_let_port_inside_an_argument_loads() {
    replayed(
        "test_a_compiled_read_of_a_computed_let_port_inside_an_argument_loads",
        Some(&bundle),
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_read_of_an_alias_let_port_loads
#[test]
fn test_a_compiled_read_of_an_alias_let_port_loads() {
    replayed(
        "test_a_compiled_read_of_an_alias_let_port_loads",
        Some(&bundle),
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_source_without_fields_is_refused
#[test]
fn test_a_compiled_source_without_fields_is_refused() {
    replayed(
        "test_a_compiled_source_without_fields_is_refused",
        Some(&bundle),
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_joined_site_keeps_its_limits
///
/// The stub route (INDEX §4): each bundle was built while emission's law was bypassed
/// (`sited_admitted` or the null-safe cell); the recorded bundle is that value. Without the
/// bypass, the joined sites' own source is blocked (`main.status == "BLOCKED"`).
#[test]
fn test_a_compiled_joined_site_keeps_its_limits() {
    const JOINED_SITES: [&str; 9] = [
        "where_chain",
        "where_conditional",
        "where_call",
        "where_cast",
        "on_membership",
        "joined_qualify",
        "reader_qualify",
        "reader_where_chain",
        "reader_let_membership",
    ];
    replayed(
        "test_a_compiled_joined_site_keeps_its_limits",
        Some(&bundle),
    );
    let mut blocked = 0;
    for (params, statuses) in stub_statuses("test_a_compiled_joined_site_keeps_its_limits") {
        let name = text(crate::forge_l5fp_plan1::lane::get(&params, "name"));
        if JOINED_SITES.iter().any(|site| name == format!("'{site}'")) {
            assert_eq!(statuses, ["BLOCKED"], "{name}");
            blocked += 1;
        }
    }
    assert!(blocked > 0, "no joined site case");
}

// Iteration 3: rows that also replace a compiled-semantics helper for one derivation and assert
// that the independent semantic verifier still refuses (pietto-compiled's `hooks.rs`).

/// tests/test_execution_compiled_families.py::test_a_compiled_aggregate_argument_of_the_source_law_replays
#[test]
fn test_a_compiled_aggregate_argument_of_the_source_law_replays() {
    replayed(
        "test_a_compiled_aggregate_argument_of_the_source_law_replays",
        Some(&bundle),
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_aggregate_argument_never_reads_a_query_parameter
#[test]
fn test_a_compiled_aggregate_argument_never_reads_a_query_parameter() {
    hooked(
        "test_a_compiled_aggregate_argument_never_reads_a_query_parameter",
        Some(&bundle),
        &none,
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_let_value_keeps_the_aggregate_argument_law
#[test]
fn test_a_compiled_let_value_keeps_the_aggregate_argument_law() {
    hooked(
        "test_a_compiled_let_value_keeps_the_aggregate_argument_law",
        Some(&bundle),
        &none,
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_read_of_a_computed_let_port_is_refused
#[test]
fn test_a_compiled_read_of_a_computed_let_port_is_refused() {
    hooked(
        "test_a_compiled_read_of_a_computed_let_port_is_refused",
        Some(&bundle),
        &none,
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_let_value_inside_an_aggregate_argument_keeps_its_law
#[test]
fn test_a_compiled_let_value_inside_an_aggregate_argument_keeps_its_law() {
    hooked(
        "test_a_compiled_let_value_inside_an_aggregate_argument_keeps_its_law",
        Some(&bundle),
        &none,
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_let_read_inside_an_argument_keeps_the_other_laws
#[test]
fn test_a_compiled_let_read_inside_an_argument_keeps_the_other_laws() {
    hooked(
        "test_a_compiled_let_read_inside_an_argument_keeps_the_other_laws",
        Some(&bundle),
        &none,
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_let_read_inside_an_argument_never_reads_a_query_parameter
#[test]
fn test_a_compiled_let_read_inside_an_argument_never_reads_a_query_parameter() {
    hooked(
        "test_a_compiled_let_read_inside_an_argument_never_reads_a_query_parameter",
        Some(&bundle),
        &none,
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_string_agg_delimiter_never_reads_a_query_parameter
#[test]
fn test_a_compiled_string_agg_delimiter_never_reads_a_query_parameter() {
    hooked(
        "test_a_compiled_string_agg_delimiter_never_reads_a_query_parameter",
        Some(&bundle),
        &none,
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_window_value_never_reads_a_let_value
#[test]
fn test_a_compiled_window_value_never_reads_a_let_value() {
    hooked(
        "test_a_compiled_window_value_never_reads_a_let_value",
        Some(&bundle),
        &none,
    );
}

/// tests/test_execution_compiled_families.py::test_a_compiled_let_of_a_query_parameter_keeps_its_aggregates
#[test]
fn test_a_compiled_let_of_a_query_parameter_keeps_its_aggregates() {
    hooked(
        "test_a_compiled_let_of_a_query_parameter_keeps_its_aggregates",
        Some(&bundle),
        &none,
    );
}

/// tests/test_execution_compiled_families.py::test_retained_unselected_requests_rederive_without_execution_or_source
///
/// The replay half (`replayed`, both `retained` cases: the source built in Rust as
/// `proof_artifact(retained=...)` builds it, the build, its load, the CAPTURE_ORDINALS and
/// DECLARATION description forges, the candidate's SQL). The live half: the source template
/// binds 1, 2, 1 to single-match signatures (owner position, scope, state, proof kinds); the
/// candidate's template binds them to the same signatures, one argument, one selected and two
/// retained single matches, and the source's SQL. `_specialize` forbidden (INDEX §4 forbid): a
/// compiled template that re-derives takes `_bind`'s `emit_compiled` arm (`rederived && compiled`
/// in `project_execution_template::_bind`), never the source specialization.
#[test]
fn test_retained_unselected_requests_rederive_without_execution_or_source() {
    use std::sync::Arc;

    use pietto_exec::_project::project_execution_template::{
        ExecutionBinding, ExecutionTemplate, bind_values, prepare_template,
    };
    use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    use pyvalue::json::Value as Json;

    type Signature = Vec<(i64, String, String, Vec<String>)>;
    let bind = |template: &Arc<ExecutionTemplate>, value: i64| -> Arc<ExecutionBinding> {
        let slots = &template.slots;
        assert_eq!(slots.len(), 1);
        let supplied = [(slots[0].clone(), PyValue::Int(pyvalue::PyInt::from(value)))];
        bind_values(template, &supplied, None).unwrap_or_else(|e| panic!("bind_values: {e:?}"))
    };
    let signature = |bound: &ExecutionBinding| -> Signature {
        match bound.artifact.fields() {
            ArtifactFields::Project(artifact) => (artifact.request.verification.completed)
                .single_matches
                .entries
                .iter()
                .map(|r| {
                    (
                        r.request.owner.declaration_position,
                        format!("{:?}", r.request.scope),
                        format!("{:?}", r.state),
                        r.proofs.iter().map(|p| format!("{:?}", p.kind)).collect(),
                    )
                })
                .collect(),
            ArtifactFields::Compiled(artifact) => (artifact.request.verification.plan)
                .all_single_matches
                .iter()
                .map(|o| {
                    (
                        o.request.owner.declaration_position,
                        format!("{:?}", o.request.scope),
                        format!("{:?}", o.assessment.state),
                        (o.assessment.proofs.iter())
                            .map(|p| format!("{:?}", p.kind))
                            .collect(),
                    )
                })
                .collect(),
        }
    };
    // The calls after `monkeypatch.setattr(project_execution_template, "_specialize", forbidden)`
    // replay as they are: no Rust compiled path reaches the source specialization.
    let specialize = |_: &Json, name: &str| -> Option<Guard> {
        (name == "project_execution_template._specialize").then(|| Box::new(()) as Guard)
    };
    let counts = hooked(
        "test_retained_unselected_requests_rederive_without_execution_or_source",
        None,
        &specialize,
    );
    // `retained` True, "let" and "capture": one build each; its first candidate is
    // `emit_compiled(root, (1,))`.
    assert_eq!((counts.cases, counts.sources.len()), (3, 3), "{counts:?}");
    let mut candidates = Vec::new();
    for (i, params) in counts.emitted_params.iter().enumerate() {
        let seen = counts.emitted_params[..i]
            .iter()
            .any(|p| format!("{p:?}") == format!("{params:?}"));
        if !seen {
            candidates.push(counts.emitted[i].clone());
        }
    }
    assert_eq!(candidates.len(), 3, "{counts:?}");
    for (source, candidate) in counts.sources.iter().zip(&candidates) {
        let source = source.artifact.clone().expect("a VERIFIED source");
        let sql = source.base().expect("an artifact").rendered.sql.clone();
        let original = prepare_template(&Artifact::EmissionArtifact(source))
            .unwrap_or_else(|e| panic!("prepare_template: {e:?}"));
        let expected: Vec<Signature> = [1, 2, 1]
            .into_iter()
            .map(|v| signature(&bind(&original, v)))
            .collect();
        assert_eq!(candidate.rendered.sql, sql);
        let plan = &candidate.request.verification.plan;
        assert_eq!(
            (plan.single_matches.len(), plan.all_single_matches.len()),
            (1, 2)
        );
        let template = prepare_template(&Artifact::CompiledEmissionArtifact(candidate.clone()))
            .unwrap_or_else(|e| panic!("prepare_template: {e:?}"));
        for (value, signatures) in [1, 2, 1].into_iter().zip(&expected) {
            let bound = bind(&template, value);
            let ArtifactFields::Compiled(artifact) = bound.artifact.fields() else {
                panic!("a compiled binding")
            };
            let plan = &artifact.request.verification.plan;
            assert_eq!(
                (plan.single_matches.len(), plan.all_single_matches.len()),
                (1, 2)
            );
            assert_eq!(&signature(&bound), signatures);
            assert_eq!(artifact.rendered.sql, sql);
            assert_eq!(bound.arguments.len(), 1);
        }
    }
}

// ---- MySQL paired forms (`_pietto_sql_paired`): the readers each check calls itself ----
//
// Projects: `stage2/prep/l5fp-plan1/dump_paired.py` (0.2.3 oracle) wrote each form's files, its
// kind and policy and the oracle's blockers under `pairing.closed()` (`_kept(form)`) into
// `tests/fixtures/forge_l5fp_plan1/paired.json`. Python's `_not_from` (a pairing reader that
// finds no form when one named function calls it, `sys._getframe(1)`) and its module stubs
// (`windowing.pairing = SimpleNamespace(...)`) are pietto-emit's `forge-hooks` reader patches
// `pairing.<reader>`, answering by the innermost caller frame
// (`pietto_project_core::_project::forge_hooks::frame`, `<python module>.<function>`).

mod paired {
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use pietto_emit::_project::forge_hooks::{Patch, patch};
    use pietto_execution::execution::_query::{
        CompileQueryError, QueryBundle, compile_query, export_bundle,
    };
    use pietto_execution::py::{Instance, Value};
    use pietto_project_base::_project::project_compiled_schema::content_pin;
    use pyvalue::PyStr;
    use pyvalue::json::Value as Json;
    use pyvalue::json_read::{Hooks, loads};

    use crate::forge_l5fp_plan1::lane::{get, list, supported, text};

    fn fixture() -> &'static Json {
        static FIXTURE: OnceLock<Json> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            let raw = include_str!("../fixtures/forge_l5fp_plan1/paired.json");
            loads(&PyStr::from(raw), &mut Hooks::default()).expect("json")
        })
    }

    fn form(n: usize) -> &'static Json {
        get(fixture(), &n.to_string())
    }

    /// `_kind(form)`.
    pub fn kind(n: usize) -> String {
        text(get(form(n), "kind"))
    }

    /// `_policy(form)`.
    pub fn policy(n: usize) -> String {
        text(get(form(n), "policy"))
    }

    /// `_kept(form)`: the oracle's blockers of the form under `pairing.closed()`.
    pub fn kept(n: usize) -> Vec<(String, String)> {
        (list(get(form(n), "closed")).iter())
            .map(|b| (text(&list(b)[0]), text(&list(b)[1])))
            .collect()
    }

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    /// `paired_forms.project(tmp_path / "p", form)`, `main.pietto` with `_swap(text, old, new)`.
    pub fn project(n: usize, swap: Option<(&str, &str)>) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "forge-l5fp-plan1-paired-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("dir");
        let Json::Object(files) = get(form(n), "files") else {
            panic!("files")
        };
        for (name, value) in files {
            let pyvalue::json::Key::Str(name) = name else {
                panic!("a file name")
            };
            let name = name.as_str().expect("UTF-8").to_owned();
            let mut body = text(value);
            if let (Some((old, new)), "main.pietto") = (swap, name.as_str()) {
                assert!(body.contains(old), "{old}");
                body = body.replace(old, new);
            }
            std::fs::write(root.join(&name), body).expect("file");
        }
        root
    }

    fn query(
        root: &std::path::Path,
        kind: &str,
        policy: &str,
    ) -> Result<std::sync::Arc<pietto_execution::execution::_query::CompiledQuery>, CompileQueryError>
    {
        let s = |t: &str| Value::Str(PyStr::from(t));
        compile_query(
            &s(root.to_str().expect("UTF-8 path")),
            &s("main.pietto"),
            &s(kind),
            &s("q16"),
            &s("mysql"),
            &s("contract.json"),
            &s(policy),
            &supported(),
        )
    }

    /// `_paired_compile(directory, kind=, policy=)`: the status and the document.
    pub fn compile(root: &std::path::Path, kind: &str, policy: &str) -> (String, Vec<u8>) {
        match query(root, kind, policy) {
            Ok(compiled) => (
                "VERIFIED".to_owned(),
                compiled.emission().expect("a document"),
            ),
            Err(CompileQueryError::CompileRejected(e)) => (e.status, e.emission),
            Err(CompileQueryError::RequestRejected(e)) => panic!("{:?}", e.failure.code),
        }
    }

    /// The document's `(code, subject.detail)` of each blocker.
    pub fn blockers(document: &[u8]) -> Vec<(String, String)> {
        let raw = PyStr::from(std::str::from_utf8(document).expect("UTF-8"));
        let json = loads(&raw, &mut Hooks::default()).expect("json");
        let Json::Array(found) = get(&json, "blockers") else {
            return Vec::new();
        };
        (found.iter())
            .map(|b| (text(get(b, "code")), text(get(get(b, "subject"), "detail"))))
            .collect()
    }

    /// `export_bundle(_paired_query(directory, kind=, policy=))`.
    pub fn bundle(root: &std::path::Path, kind: &str, policy: &str) -> QueryBundle {
        let compiled = query(root, kind, policy).unwrap_or_else(|_| panic!("not compiled"));
        let bundle = export_bundle(&Value::Object(Instance::CompiledQuery(compiled)));
        (*bundle.unwrap_or_else(|e| panic!("{:?}", e.failure.code))).clone()
    }

    /// `_load_refusal(bundle, payload)`: the `RequestRejected` code and detail.
    pub fn load_refusal(bundle: &QueryBundle, payload: &[u8]) -> (String, Option<String>) {
        let pin = content_pin(payload).expect("pin");
        let s = |t: &str| Value::Str(PyStr::from(t));
        match pietto_execution::execution::_query::load_bundle(
            &Value::Bytes(payload.to_vec()),
            &s(&pin),
            &s(&bundle.producer),
            &s(&bundle.compatibility),
            &supported(),
        ) {
            Ok(_) => panic!("loaded"),
            Err(e) => (e.failure.code.clone(), e.failure.detail.clone()),
        }
    }

    /// `bundle.payload.replace(old.encode(), new.encode())`, which must change it.
    pub fn replaced(payload: &[u8], old: &str, new: &str) -> Vec<u8> {
        let (old, new) = (old.as_bytes(), new.as_bytes());
        let mut out = Vec::new();
        let mut rest = payload;
        while let Some(at) = rest.windows(old.len()).position(|w| w == old) {
            out.extend_from_slice(&rest[..at]);
            out.extend_from_slice(new);
            rest = &rest[at + old.len()..];
        }
        out.extend_from_slice(rest);
        assert_ne!(out, payload);
        out
    }

    thread_local! {
        static TARGET: Cell<&'static str> = const { Cell::new("") };
        static FORM: Cell<usize> = const { Cell::new(0) };
        static CALLS: Cell<usize> = const { Cell::new(0) };
    }

    type Reader = fn(&str) -> Option<Option<usize>>;

    fn not_from_reader(caller: &str) -> Option<Option<usize>> {
        (caller == TARGET.get()).then(|| {
            CALLS.set(CALLS.get() + 1);
            None
        })
    }

    /// `_not_from(monkeypatch, reader, filename, function)`: `pairing.<reader>` finds no form when
    /// `function` (`<python module>.<function>`) calls it; the count of those calls.
    pub fn not_from(reader: &'static str, function: &'static str) -> Patch {
        TARGET.set(function);
        CALLS.set(0);
        patch(reader, not_from_reader as Reader)
    }

    pub fn calls() -> usize {
        CALLS.get()
    }

    fn module_reader(caller: &str) -> Option<Option<usize>> {
        caller.starts_with(TARGET.get()).then(|| Some(FORM.get()))
    }

    /// `<module>.pairing = SimpleNamespace(<reader>=lambda _: form, ...)`: `reader` answers `form`
    /// to every function of `module` (`project_sql_emission_windows.`), the real one elsewhere.
    pub fn module_form(reader: &'static str, module: &'static str, form: usize) -> Patch {
        TARGET.set(module);
        FORM.set(form);
        patch(reader, module_reader as Reader)
    }

    fn fooled_reader(caller: &str) -> Option<Option<usize>> {
        use pietto_emit::_project::project_sql_emission_rows::AS_MAIN;
        (caller == TARGET.get() && !AS_MAIN.with(Cell::get)).then(|| Some(FORM.get()))
    }

    /// `test_mysql_each_compiled_s17_check_refuses_a_bundle_by_itself`'s reader: `form` when
    /// `function` calls `compiled_form` outside `rows.AS_MAIN`, the real one otherwise.
    pub fn fooled(function: &'static str, form: usize) -> Patch {
        TARGET.set(function);
        FORM.set(form);
        patch("pairing.compiled_form", fooled_reader as Reader)
    }
}

const PAIRED_MAIN: &str = "PIE-B1008";

/// `_S14_LAW`: the compiled replay's S14 law.
fn s14_law(form: usize) -> &'static str {
    match form {
        30 => "COMPILED_AGGREGATE_ARGUMENT",
        _ => "COMPILED_OPERATOR",
    }
}

/// `_S17_LAW.get(form, "COMPILED_PHYSICAL_DOMAIN")`: main's refusal of an S17 bundle.
fn s17_law(form: usize) -> &'static str {
    match form {
        41 | 42 => "COMPILED_UNARY_DOMAIN",
        _ => "COMPILED_PHYSICAL_DOMAIN",
    }
}

fn refusal(code: &str, detail: &str) -> (String, Option<String>) {
    (code.to_owned(), Some(detail.to_owned()))
}

/// tests/test_execution_compiled_families.py::test_mysql_paired_statement_without_its_sql_keeps_the_main_output
///
/// `pairing.sql_form` answering False and `emission.verify_project_sql_emission` refusing
/// (`EmissionVerification(("forced",))`) each leave main's document.
#[test]
fn test_mysql_paired_statement_without_its_sql_keeps_the_main_output() {
    use pietto_emit::_project::forge_hooks::patch;
    use pietto_emit::_project::project_sql_emission::EmissionArtifact;
    use pietto_emit::_project::project_sql_emission_contract::PreparedEmission;
    use pietto_emit::_project::project_sql_emission_paired::closed;
    use pietto_emit::_project::project_sql_emission_verification::EmissionVerification;
    use std::sync::Arc;
    fn no_sql(_: &str, _: usize) -> Option<bool> {
        Some(false)
    }
    fn forced(_: &Arc<dyn EmissionArtifact>, _: &Arc<PreparedEmission>) -> EmissionVerification {
        EmissionVerification {
            issues: vec!["forced".to_owned()],
        }
    }
    type Verify = fn(&Arc<dyn EmissionArtifact>, &Arc<PreparedEmission>) -> EmissionVerification;
    for form in [1, 3, 7, 17, 25, 28, 30, 31, 32, 37, 41, 45] {
        let (kind, policy) = (paired::kind(form), paired::policy(form));
        let root = paired::project(form, None);
        let before = closed(|| paired::compile(&root, &kind, &policy));
        assert_eq!(paired::blockers(&before.1), paired::kept(form), "{form}");
        {
            let _sql = patch(
                "pairing.sql_form",
                no_sql as fn(&str, usize) -> Option<bool>,
            );
            assert_eq!(paired::compile(&root, &kind, &policy), before, "{form}");
        }
        {
            let _verify = patch("emission.verify_project_sql_emission", forced as Verify);
            assert_eq!(paired::compile(&root, &kind, &policy), before, "{form}");
        }
        assert_eq!(
            paired::compile(&root, &kind, &policy).0,
            "VERIFIED",
            "{form}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// tests/test_execution_compiled_families.py::test_mysql_live_verifier_pairs_the_statement_itself
#[test]
fn test_mysql_live_verifier_pairs_the_statement_itself() {
    for (form, old, new) in [
        (1, "\"雪\"", "\"雨\""),
        (
            6,
            "            order by k\n",
            "            order by k desc\n",
        ),
    ] {
        let root = paired::project(form, Some((old, new)));
        let _stub = paired::module_form(
            "pairing.project_form",
            "project_sql_emission_windows.",
            form,
        );
        let (_, document) = paired::compile(&root, &paired::kind(form), "preserve");
        assert_eq!(
            paired::blockers(&document),
            [(PAIRED_MAIN.to_owned(), "plan_ast_correspondence".to_owned())],
            "{form}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// The live `_not_from` rows: each `(form, function)` keeps the `closed()` document.
fn live_not_from(cases: &[(usize, &'static str)], with_policy: bool) {
    use pietto_emit::_project::project_sql_emission_paired::closed;
    for &(form, function) in cases {
        let kind = paired::kind(form);
        let policy = if with_policy {
            paired::policy(form)
        } else {
            "preserve".to_owned()
        };
        let root = paired::project(form, None);
        let before = closed(|| paired::compile(&root, &kind, &policy));
        let _reader = paired::not_from("pairing.project_form", function);
        assert_eq!(
            paired::compile(&root, &kind, &policy),
            before,
            "{form} {function}"
        );
        assert!(paired::calls() > 0, "{form} {function}: never called");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// The compiled `_not_from` rows: each `(form, function)` bundle keeps main's refusal.
fn compiled_not_from(cases: &[(usize, &'static str, &str)], with_policy: bool) {
    for &(form, function, detail) in cases {
        let kind = paired::kind(form);
        let policy = if with_policy {
            paired::policy(form)
        } else {
            "preserve".to_owned()
        };
        let root = paired::project(form, None);
        let bundle = paired::bundle(&root, &kind, &policy);
        let _reader = paired::not_from("pairing.compiled_form", function);
        assert_eq!(
            paired::load_refusal(&bundle, &bundle.payload),
            refusal("PIE-R1004", detail),
            "{form} {function}"
        );
        assert!(paired::calls() > 0, "{form} {function}: never called");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// tests/test_execution_compiled_families.py::test_mysql_each_live_aggregate_check_pairs_the_statement_itself
#[test]
fn test_mysql_each_live_aggregate_check_pairs_the_statement_itself() {
    let mut cases = Vec::new();
    for function in [
        "project_sql_emission_aggregation.value_column",
        "project_sql_emission_verification._verify_aggregate_body",
    ] {
        cases.extend([3, 17, 25].map(|form| (form, function)));
    }
    live_not_from(&cases, false);
}

/// tests/test_execution_compiled_families.py::test_mysql_each_compiled_aggregate_check_pairs_the_bundle_itself
#[test]
fn test_mysql_each_compiled_aggregate_check_pairs_the_bundle_itself() {
    let mut cases = Vec::new();
    for function in [
        "project_completed_semantics.derive_compiled_semantics",
        "project_sql_emission_aggregation.build_compiled_stage",
        "project_compiled_verification.verify_unit_body",
        "project_completed_semantics.verify_compiled_semantics",
    ] {
        cases.extend([3, 17, 25].map(|form| (form, function, "COMPILED_AGGREGATE_ARGUMENT")));
    }
    compiled_not_from(&cases, false);
}

/// tests/test_execution_compiled_families.py::test_mysql_each_live_join_shape_check_pairs_the_statement_itself
#[test]
fn test_mysql_each_live_join_shape_check_pairs_the_statement_itself() {
    let mut cases = Vec::new();
    for function in [
        "project_sql_emission_ast._emission_blockers",
        "project_sql_emission_verification.verify_row_query",
    ] {
        cases.extend([28, 30, 31].map(|form| (form, function)));
    }
    live_not_from(&cases, true);
}

/// tests/test_execution_compiled_families.py::test_mysql_compiled_s14_law_pairs_the_bundle_itself
#[test]
fn test_mysql_compiled_s14_law_pairs_the_bundle_itself() {
    let derive = "project_completed_semantics.derive_compiled_semantics";
    compiled_not_from(
        &[28, 30, 31].map(|form| (form, derive, s14_law(form))),
        true,
    );
}

/// tests/test_execution_compiled_families.py::test_mysql_each_live_s17_check_pairs_the_statement_itself
#[test]
fn test_mysql_each_live_s17_check_pairs_the_statement_itself() {
    let mut cases = Vec::new();
    cases.extend([32, 35, 36, 40, 43, 44].map(|f| (f, "project_sql_emission_rows._binary")));
    cases.extend([41, 43].map(|f| (f, "project_sql_emission_rows.build_row_value")));
    cases.extend(
        [32, 36, 38, 41, 42, 44, 45]
            .map(|f| (f, "project_sql_emission_verification._row_realization")),
    );
    live_not_from(&cases, false);
}

/// tests/test_execution_compiled_families.py::test_mysql_each_compiled_s17_check_pairs_the_bundle_itself
#[test]
fn test_mysql_each_compiled_s17_check_pairs_the_bundle_itself() {
    let mut cases = Vec::new();
    for function in [
        "project_completed_semantics.derive_compiled_semantics",
        "project_completed_semantics.verify_compiled_semantics",
    ] {
        cases.extend([32, 36, 38, 41, 43, 44, 45].map(|form| (form, function, s17_law(form))));
    }
    compiled_not_from(&cases, false);
}

/// tests/test_execution_compiled_families.py::test_mysql_live_verifier_pairs_an_s17_statement_itself
#[test]
fn test_mysql_live_verifier_pairs_an_s17_statement_itself() {
    for (form, old, new) in [(40, "cash * 2", "cash * 3"), (41, "= -cash", "= -(-cash)")] {
        let root = paired::project(form, Some((old, new)));
        let _stub = paired::module_form("pairing.project_form", "project_sql_emission_rows.", form);
        let (_, document) = paired::compile(&root, "table", "preserve");
        assert_eq!(
            paired::blockers(&document),
            [(PAIRED_MAIN.to_owned(), "plan_ast_correspondence".to_owned())],
            "{form}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// tests/test_execution_compiled_families.py::test_mysql_each_compiled_s17_check_refuses_a_bundle_by_itself
///
/// The verifier's finding of a derivation it does not confirm has no public detail
/// (`("PIE-R1999", None)`).
#[test]
fn test_mysql_each_compiled_s17_check_refuses_a_bundle_by_itself() {
    for function in [
        "project_completed_semantics.derive_compiled_semantics",
        "project_completed_semantics.verify_compiled_semantics",
    ] {
        for (form, old, new) in [
            (40, "[\"Int\",\"2\"]", "[\"Int\",\"3\"]"),
            (41, "c_cash", "c_\u{212a}"),
        ] {
            let root = paired::project(form, None);
            let bundle = paired::bundle(&root, &paired::kind(form), "preserve");
            let payload = paired::replaced(&bundle.payload, old, new);
            let _reader = paired::fooled(function, form);
            let expected = if function.ends_with("derive_compiled_semantics") {
                ("PIE-R1999".to_owned(), None)
            } else {
                refusal("PIE-R1004", s17_law(form))
            };
            assert_eq!(
                paired::load_refusal(&bundle, &payload),
                expected,
                "{form} {function}"
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}

/// tests/test_execution_compiled_families.py::test_mysql_paired_bundle_failing_open_loads_as_main
///
/// Python's `sql_form` raising `RuntimeError("forced")` is type-enforced away (`sql_form -> bool`;
/// the open load's other outcomes are `Err`s, `if let Ok` in `load_compiled`): the reader
/// answering False takes the same closed load.
#[test]
fn test_mysql_paired_bundle_failing_open_loads_as_main() {
    use pietto_emit::_project::forge_hooks::patch;
    fn fail(_: &str, _: usize) -> Option<bool> {
        Some(false)
    }
    for form in [1, 7] {
        let root = paired::project(form, None);
        let bundle = paired::bundle(&root, &paired::kind(form), "preserve");
        let _fail = patch("pairing.sql_form", fail as fn(&str, usize) -> Option<bool>);
        // `paired_forms.S16` is forms 0 to 2.
        let detail = if form < 3 {
            "COMPILED_WINDOW_STATIC"
        } else {
            "COMPILED_WINDOW_FUNCTION"
        };
        assert_eq!(
            paired::load_refusal(&bundle, &bundle.payload),
            refusal("PIE-R1008", detail),
            "{form}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// tests/test_execution_compiled_families.py::test_mysql_compiled_window_stage_pairs_the_bundle_itself
#[test]
fn test_mysql_compiled_window_stage_pairs_the_bundle_itself() {
    let root = paired::project(7, None);
    let bundle = paired::bundle(&root, &paired::kind(7), "preserve");
    let payload = paired::replaced(&bundle.payload, "\"min\"", "\"max\"");
    let _stub = paired::module_form("pairing.compiled_form", "project_sql_emission_windows.", 7);
    assert_eq!(
        paired::load_refusal(&bundle, &payload),
        refusal("PIE-R1004", "COMPILED_WINDOW_AGGREGATE_CASTS")
    );
    let _ = std::fs::remove_dir_all(&root);
}

thread_local! {
    /// Each spied `verify_logical_export` call: its damages' outcomes and whether the description
    /// held a `source_unique` record.
    static UNMAPPED: std::cell::RefCell<Vec<(Vec<String>, bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The recording spy of `verification.verify_logical_export` for the unmapped-request row: the
/// test's damages of the captured description, each checked against the same plan and references.
fn unmapped_spy(
    description: &pietto_project_base::_project::project_compiled_schema::Description,
    ast: &pietto_ast::ast_nodes::Ast,
    checked: &pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification,
    references: &indexmap::IndexMap<
        usize,
        pietto_project_base::_project::project_compiled_schema::Address,
    >,
) {
    use pietto_compiled::_project::project_compiled_verification::verify_logical_export;
    use pietto_project_base::_project::project_compiled_schema::{Description, Record, fields_of};
    let check = |candidate: &Description| match verify_logical_export(
        candidate, ast, checked, references,
    ) {
        Ok(()) => "ok".to_owned(),
        Err(e) => format!("{e:?}"),
    };
    let changed = |kind: &str, name: &str, value: &dyn Fn(&CompiledValue) -> CompiledValue| {
        let mut candidate = description.clone();
        let record: &mut Record = (candidate.members.iter_mut())
            .flat_map(|(_, records)| records.iter_mut())
            .find(|r| r.address.kind == kind)
            .unwrap_or_else(|| panic!("a {kind} record"));
        let at = (fields_of(kind).expect("a kind").iter())
            .position(|f| *f == name)
            .expect("a field");
        record.values[at] = value(&record.values[at]);
        candidate
    };
    let removed = |kind: &str| {
        let mut candidate = description.clone();
        for (_, records) in &mut candidate.members {
            records.retain(|r| r.address.kind != kind);
        }
        candidate
    };
    let mut outcomes = vec![check(description)];
    let tuple = |items: &[&str]| {
        CompiledValue::Tuple(
            items
                .iter()
                .map(|s| CompiledValue::Str((*s).to_owned()))
                .collect(),
        )
    };
    outcomes.push(check(&changed("field", "logical", &|_| {
        tuple(&["Bool", "non_null"])
    })));
    outcomes.push(check(&changed("use", "ordinal", &|_| {
        CompiledValue::Int(99)
    })));
    outcomes.push(check(&changed("request", "pairs", &|pairs| match pairs {
        CompiledValue::Tuple(pairs) => CompiledValue::Tuple(
            (pairs.iter())
                .map(|pair| match pair {
                    CompiledValue::Tuple(pair) => {
                        CompiledValue::Tuple(pair.iter().rev().cloned().collect())
                    }
                    other => panic!("a pair {other:?}"),
                })
                .collect(),
        ),
        other => panic!("pairs {other:?}"),
    })));
    assert!(description.records().any(|r| r.address.kind == "site"));
    outcomes.push(check(&removed("site")));
    let keyed = description
        .records()
        .any(|r| r.address.kind == "source_unique");
    if keyed {
        outcomes.push(check(&removed("source_unique")));
    }
    UNMAPPED.with(|seen| seen.borrow_mut().push((outcomes, keyed)));
}

/// tests/test_execution_compiled_families.py::test_retained_unselected_request_does_not_require_execution_mapping
///
/// The replay half (`replayed`; postgres and mysql, the 7 variants: the source built in Rust as
/// `retained_unmapped_source` builds it (`proof_artifact(retained=True)` over the variant's
/// project), the build, its load and the candidate's SQL). The live half: the source's template
/// and the candidate's bind 2 to every slot with the same SQL and single-match signatures (2 all,
/// 1 selected) over 2 sources; the loaded description has one logical source, no field physical.
/// The `verify_logical_export` spy (pietto-compiled `forge-hooks`): one call per build; the
/// damaged field, use and request are refused (COMPILED_RETAINED_SOURCE_FIELD, USE_INPUT,
/// REQUEST_INPUTS) and so are the inventories without `site` (LITERAL_INVENTORY) and, for `key`,
/// without `source_unique` (KEY_INVENTORY).
#[test]
fn test_retained_unselected_request_does_not_require_execution_mapping() {
    use std::sync::Arc;

    use pietto_emit::_project::forge_hooks::patch;
    use pietto_exec::_project::project_execution_template::{
        ExecutionBinding, ExecutionTemplate, bind_values, prepare_template,
    };
    use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;

    type Spy = fn(
        &pietto_project_base::_project::project_compiled_schema::Description,
        &pietto_ast::ast_nodes::Ast,
        &pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification,
        &indexmap::IndexMap<usize, pietto_project_base::_project::project_compiled_schema::Address>,
    );
    type Signature = Vec<(i64, String, String, Vec<String>)>;
    let bind = |template: &Arc<ExecutionTemplate>| -> Arc<ExecutionBinding> {
        let supplied: Vec<_> = (template.slots.iter())
            .map(|slot| (slot.clone(), PyValue::Int(pyvalue::PyInt::from(2))))
            .collect();
        bind_values(template, &supplied, None).unwrap_or_else(|e| panic!("bind_values: {e:?}"))
    };
    let signature = |bound: &ExecutionBinding| -> Signature {
        match bound.artifact.fields() {
            ArtifactFields::Project(artifact) => (artifact.request.verification.completed)
                .single_matches
                .entries
                .iter()
                .map(|r| {
                    (
                        r.request.owner.declaration_position,
                        format!("{:?}", r.request.scope),
                        format!("{:?}", r.state),
                        r.proofs.iter().map(|p| format!("{:?}", p.kind)).collect(),
                    )
                })
                .collect(),
            ArtifactFields::Compiled(artifact) => (artifact.request.verification.plan)
                .all_single_matches
                .iter()
                .map(|o| {
                    (
                        o.request.owner.declaration_position,
                        format!("{:?}", o.request.scope),
                        format!("{:?}", o.assessment.state),
                        (o.assessment.proofs.iter())
                            .map(|p| format!("{:?}", p.kind))
                            .collect(),
                    )
                })
                .collect(),
        }
    };
    UNMAPPED.with(|seen| seen.borrow_mut().clear());
    let counts = {
        let _spy = patch("verification.verify_logical_export", unmapped_spy as Spy);
        replayed(
            "test_retained_unselected_request_does_not_require_execution_mapping",
            Some(&bundle),
        )
    };
    assert_eq!((counts.cases, counts.sources.len()), (14, 14), "{counts:?}");
    let mut candidates = Vec::new();
    for (i, params) in counts.emitted_params.iter().enumerate() {
        let seen = counts.emitted_params[..i]
            .iter()
            .any(|p| format!("{p:?}") == format!("{params:?}"));
        if !seen {
            candidates.push(counts.emitted[i].clone());
        }
    }
    assert_eq!(candidates.len(), 14, "{counts:?}");
    for (source, candidate) in counts.sources.iter().zip(&candidates) {
        assert_eq!(source.status, "VERIFIED");
        let source = source.artifact.clone().expect("a VERIFIED source");
        let base = source.base().expect("an artifact");
        assert_eq!(
            base.request
                .verification
                .completed
                .single_match_requests
                .len(),
            2
        );
        assert_eq!(base.request.sources.len(), 2);
        let accepted = bind(
            &prepare_template(&Artifact::EmissionArtifact(source.clone()))
                .unwrap_or_else(|e| panic!("prepare_template: {e:?}")),
        );
        let template = prepare_template(&Artifact::CompiledEmissionArtifact(candidate.clone()))
            .unwrap_or_else(|e| panic!("prepare_template: {e:?}"));
        let bound = bind(&template);
        let ArtifactFields::Compiled(artifact) = bound.artifact.fields() else {
            panic!("a compiled binding")
        };
        let ArtifactFields::Project(original) = accepted.artifact.fields() else {
            panic!("a source binding")
        };
        assert_eq!(artifact.rendered.sql, original.rendered.sql);
        let plan = &artifact.request.verification.plan;
        assert_eq!(
            (plan.all_single_matches.len(), plan.single_matches.len()),
            (2, 1)
        );
        assert_eq!(artifact.request.sources.len(), 2);
        assert_eq!(signature(&bound), signature(&accepted));
        let records: Vec<_> = (candidate.request.verification.completed.root.description)
            .records()
            .cloned()
            .collect();
        let at = |address: &pietto_project_base::_project::project_compiled_schema::Address| {
            records
                .iter()
                .find(|r| r.address == *address)
                .expect("a record")
        };
        let logical: Vec<_> = (records.iter())
            .filter(|r| {
                r.address.kind == "source" && matches!(r.get("namespace"), Ok(CompiledValue::None))
            })
            .collect();
        assert_eq!(logical.len(), 1);
        let Ok(CompiledValue::Tuple(fields)) = logical[0].get("fields") else {
            panic!("fields")
        };
        for field in fields {
            let CompiledValue::Address(field) = field else {
                panic!("a field address")
            };
            assert!(matches!(at(field).get("physical"), Ok(CompiledValue::None)));
        }
    }
    let seen = UNMAPPED.with(|seen| seen.borrow().clone());
    assert_eq!(seen.len(), 14, "one verify_logical_export call per build");
    let expected = |code: &str| format!("\"COMPILED_RETAINED_{code}\"");
    for (outcomes, keyed) in &seen {
        assert_eq!(outcomes[0], "ok");
        let codes = [
            "SOURCE_FIELD",
            "USE_INPUT",
            "REQUEST_INPUTS",
            "LITERAL_INVENTORY",
        ];
        for (outcome, code) in outcomes[1..5].iter().zip(codes) {
            assert!(outcome.contains(&expected(code)), "{code}: {outcome}");
        }
        if *keyed {
            assert!(
                outcomes[5].contains(&expected("KEY_INVENTORY")),
                "{}",
                outcomes[5]
            );
        }
    }
    assert_eq!(
        seen.iter().filter(|(_, keyed)| *keyed).count(),
        2,
        "the two `key` variants"
    );
}

/// The recording spy of `verification.verify_logical_export` for the unselected relation reads:
/// the `unused` owner's membership and scalar reads (block uses of column 0) forged, each checked
/// against the same plan and references.
fn relation_spy(
    description: &pietto_project_base::_project::project_compiled_schema::Description,
    ast: &pietto_ast::ast_nodes::Ast,
    checked: &pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification,
    references: &indexmap::IndexMap<
        usize,
        pietto_project_base::_project::project_compiled_schema::Address,
    >,
) {
    use pietto_compiled::_project::project_compiled_verification::verify_logical_export;
    use pietto_project_base::_project::project_compiled_schema::{Description, Record};
    let records: Vec<&Record> = description.records().collect();
    let at = |value: &CompiledValue| -> &Record {
        let CompiledValue::Address(address) = value else {
            panic!("an address {value:?}")
        };
        records
            .iter()
            .find(|r| r.address == *address)
            .expect("a record")
    };
    let field = |record: &Record, name: &str| record.get(name).expect("a field").clone();
    let unused: Vec<&Record> = (records.iter().copied())
        .filter(|r| {
            r.address.kind == "expression_block_use"
                && field(r, "column") == CompiledValue::Int(0)
                && field(at(&field(at(&field(r, "consumer")), "owner")), "label")
                    == CompiledValue::Str("unused".to_owned())
        })
        .collect();
    let [membership, scalar_read] = unused[..] else {
        panic!("two unused reads of column 0")
    };
    let operation = at(&field(membership, "operation"));
    let scalar_operation = at(&field(scalar_read, "operation"));
    let operator = |a: &str, b: &str| {
        CompiledValue::Tuple(vec![
            CompiledValue::Str(a.to_owned()),
            CompiledValue::Str(b.to_owned()),
        ])
    };
    assert_eq!(
        field(scalar_operation, "operator"),
        operator("scalar", "scalar")
    );
    let with = |record: &Record, values: Vec<CompiledValue>| Record {
        address: record.address.clone(),
        values,
    };
    let changed = |values: &[CompiledValue], at: usize, value: CompiledValue| {
        let mut values = values.to_vec();
        values[at] = value;
        values
    };
    let consumer = field(membership, "consumer");
    let forges = [
        with(
            operation,
            changed(&operation.values, 0, operator("relation_membership", "in")),
        ),
        with(membership, {
            let mut values = changed(&membership.values, 2, consumer);
            values[3] = CompiledValue::Int(0);
            values
        }),
        with(
            scalar_operation,
            changed(&scalar_operation.values, 0, operator("exists", "exists")),
        ),
        with(
            scalar_read,
            changed(&scalar_read.values, 3, CompiledValue::None),
        ),
    ];
    let mut outcomes = Vec::new();
    for forged in forges {
        let mut candidate: Description = description.clone();
        for (_, group) in &mut candidate.members {
            for record in group.iter_mut() {
                if record.address == forged.address {
                    *record = forged.clone();
                }
            }
        }
        outcomes.push(
            match verify_logical_export(&candidate, ast, checked, references) {
                Ok(()) => "ok".to_owned(),
                Err(e) => format!("{e:?}"),
            },
        );
    }
    UNMAPPED.with(|seen| seen.borrow_mut().push((outcomes, false)));
}

/// tests/test_execution_compiled_families.py::test_retained_unselected_relation_reads_export_and_verify
///
/// The replay half (`replayed`, `shared_reads` False and True: the source built in Rust as
/// `proof_artifact(retained=True)` over the test's `join_witness` project, the build, its load,
/// the candidate's SQL == the source's). Each build's block uses name the oracle's operation,
/// column, producer and consumer owners; the `verify_logical_export` spy (one call per build):
/// another operator or producer for the membership read, another operator or no column for the
/// scalar read, are refused (COMPILED_RETAINED_EXPRESSION, BLOCK_READ).
#[test]
fn test_retained_unselected_relation_reads_export_and_verify() {
    use pietto_emit::_project::forge_hooks::patch;
    use pietto_project_base::_project::project_compiled_schema::{Address, Record};
    type Spy = fn(
        &pietto_project_base::_project::project_compiled_schema::Description,
        &pietto_ast::ast_nodes::Ast,
        &pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification,
        &indexmap::IndexMap<usize, Address>,
    );
    UNMAPPED.with(|seen| seen.borrow_mut().clear());
    let counts = {
        let _spy = patch("verification.verify_logical_export", relation_spy as Spy);
        replayed(
            "test_retained_unselected_relation_reads_export_and_verify",
            Some(&bundle),
        )
    };
    assert_eq!((counts.cases, counts.sources.len()), (2, 2), "{counts:?}");
    let s = |t: &str| CompiledValue::Str(t.to_owned());
    let pair = |a: &str, b: &str| CompiledValue::Tuple(vec![s(a), s(b)]);
    let read = |operator: CompiledValue, column: CompiledValue, consumer: &str| {
        (operator, column, s("ranked_ids"), s(consumer))
    };
    let unused = vec![
        read(
            pair("relation_membership", "not_in"),
            CompiledValue::Int(0),
            "unused",
        ),
        read(pair("exists", "exists"), CompiledValue::None, "unused"),
        read(pair("scalar", "scalar"), CompiledValue::Int(0), "unused"),
    ];
    let mut shared = vec![
        read(
            pair("relation_membership", "not_in"),
            CompiledValue::Int(0),
            "ranked",
        ),
        read(
            pair("relation_membership", "in"),
            CompiledValue::Int(0),
            "result",
        ),
    ];
    shared.extend(unused.clone());
    let mut found = Vec::new();
    for (source, candidate) in counts.sources.iter().zip(&counts.emitted) {
        let source = source.artifact.clone().expect("a VERIFIED source");
        assert_eq!(
            candidate.rendered.sql,
            source.base().expect("an artifact").rendered.sql
        );
        let description = &candidate.request.verification.completed.root.description;
        let records: Vec<&Record> = description.records().collect();
        let at = |value: &CompiledValue| -> &Record {
            let CompiledValue::Address(address) = value else {
                panic!("an address {value:?}")
            };
            records
                .iter()
                .find(|r| r.address == *address)
                .expect("a record")
        };
        let get = |record: &Record, name: &str| record.get(name).expect("a field").clone();
        let label = |value: &CompiledValue| get(at(&get(at(value), "owner")), "label");
        found.push(
            (records.iter())
                .filter(|r| r.address.kind == "expression_block_use")
                .map(|r| {
                    (
                        get(at(&get(r, "operation")), "operator"),
                        get(r, "column"),
                        label(&get(r, "producer")),
                        label(&get(r, "consumer")),
                    )
                })
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(found, [unused, shared]);
    let seen = UNMAPPED.with(|seen| seen.borrow().clone());
    assert_eq!(seen.len(), 2, "one verify_logical_export call per build");
    let codes = ["EXPRESSION", "BLOCK_READ", "EXPRESSION", "BLOCK_READ"];
    for (outcomes, _) in &seen {
        for (outcome, code) in outcomes.iter().zip(codes) {
            assert!(
                outcome.contains(&format!("\"COMPILED_RETAINED_{code}\"")),
                "{code}: {outcome}"
            );
        }
    }
}

/// tests/test_execution_compiled_families.py::test_aggregate_composition_preserves_leaf_ports_and_closes_readers
///
/// Each composition (both literal policies) replays (`build_compiled` -> `load_compiled` ->
/// `emit_compiled`, the oracle's SQL); the live emission verifies, its stage aggregates are the
/// leaf functions then `count`, each over its own call, every `sum` nullable; the public
/// document of `coalesce(sum(value), 0)` is not nullable; `prepare_output` of the replay and of
/// the live artifact agree on each column's label and nullability. The emission observation
/// half (`portable.export_emission_observation`, `pure.parse_emission_observation`,
/// `portable.verify_emission_observation`) is the test-side readers' and retires with them
/// (L3-RULINGS 2026-12-07T09:18Z, harness-helper rows).
#[test]
fn test_aggregate_composition_preserves_leaf_ports_and_closes_readers() {
    use pietto_emit::_project::project_sql_emission::serialize_project_sql_emission;
    use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, RowColumn, Unit};
    use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
    use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
    use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
    use pietto_plan::_project::project_sql_plan_aggregation::Aggregate;
    use pietto_project_core::py::BoolOrStr;
    use pietto_results::_project::project_result_output::{Column, prepare_output};
    use pyvalue::json::Value as Json;
    use pyvalue::json_read::{Hooks, loads};

    use crate::forge_l5fp_plan1::lane::{get, list};

    let counts = replayed(
        "test_aggregate_composition_preserves_leaf_ports_and_closes_readers",
        None,
    );
    assert_eq!(
        (counts.cases, counts.sources.len(), counts.emitted.len()),
        (24, 24, 24),
        "{counts:?}"
    );
    let output = |artifact: InspectionArtifact| {
        let output = prepare_output(&artifact, None).unwrap_or_else(|_| panic!("prepare_output"));
        (output.columns.iter())
            .map(|column| match column {
                Column::Output(c) => {
                    let r = c.realization.as_ref().expect("a realization");
                    (c.label.clone(), format!("{:?}", r.nullable))
                }
                Column::Nested(_) => panic!("a nested column"),
            })
            .collect::<Vec<_>>()
    };
    for ((source, candidate), params) in (counts.sources.iter())
        .zip(&counts.emitted)
        .zip(&counts.emitted_params)
    {
        let expression = text(get(params, "expression"));
        let expression = expression.trim_matches('\'');
        // `('sum', 'count')`: the leaf functions' Python repr.
        let leaf = text(get(params, "leaf_functions"));
        let mut functions: Vec<String> = (leaf.split('\''))
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect();
        functions.push("count".to_owned());
        assert_eq!(source.status, "VERIFIED", "{params:?}");
        let artifact = source.artifact.clone().expect("a VERIFIED source");
        let base = artifact.base().expect("an artifact");
        assert!(
            verify_project_sql_emission(&artifact, &base.request).verified(),
            "{params:?}"
        );
        let Query::SQLRowQuery(query) = &base.rendered.ast else {
            panic!("{params:?}: a row query")
        };
        let aggregates: Vec<_> = (query.bodies.iter())
            .flat_map(|unit| match unit {
                Unit::Row(body) => (body.columns.iter())
                    .filter_map(|column| match column {
                        RowColumn::AggregateValue(column) => Some(column.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            })
            .collect();
        let observed: Vec<_> = aggregates.iter().map(|a| a.function.clone()).collect();
        assert_eq!(observed, functions, "{params:?}");
        let mut calls = Vec::new();
        for column in &aggregates {
            let OrCompiled::Project(aggregate) = &column.aggregate else {
                panic!("{params:?}: a live aggregate")
            };
            let call = match &aggregate.source {
                Aggregate::ProjectAggregateExpressionAnalysis(a) => a.call(&base.arena),
                Aggregate::ProjectJoinedAggregateOccurrence(a) => a.call,
            };
            if !calls.contains(&call) {
                calls.push(call);
            }
            if column.function == "sum" {
                let realization = column.column.realization.as_ref().expect("a realization");
                assert!(
                    matches!(realization.nullable, BoolOrStr::Bool(true)),
                    "{params:?}: sum is nullable"
                );
            }
        }
        assert_eq!(calls.len(), aggregates.len(), "{params:?}: one call each");
        if expression == "coalesce(sum(value), 0)" {
            let document = serialize_project_sql_emission(source).expect("serialized");
            let document = String::from_utf8(document).expect("utf-8");
            let document = loads(&PyStr::from(document.as_str()), &mut Hooks::default())
                .expect("a JSON document");
            let columns = list(get(&document, "columns"));
            assert!(
                matches!(get(&columns[0], "nullable"), Json::Bool(false)),
                "{params:?}: not nullable"
            );
        }
        assert_eq!(candidate.rendered.sql, base.rendered.sql, "{params:?}");
        assert_eq!(
            output(InspectionArtifact::Compiled(candidate.clone())),
            output(InspectionArtifact::Project(artifact.clone())),
            "{params:?}"
        );
    }
}

thread_local! {
    /// The retained unit's checked plan of each spied `verify_logical_export` call.
    static REORDERED: std::cell::RefCell<
        Vec<std::sync::Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlan>>,
    > = const { std::cell::RefCell::new(Vec::new()) };
}

/// The capturing spy of `verification.verify_logical_export` for the reordered reverse match:
/// `logical.append(checked.plan)` (the real check runs after it).
fn reordered_spy(
    _: &pietto_project_base::_project::project_compiled_schema::Description,
    _: &pietto_ast::ast_nodes::Ast,
    checked: &pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification,
    _: &indexmap::IndexMap<usize, pietto_project_base::_project::project_compiled_schema::Address>,
) {
    use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as P;
    let P::ProjectSQLPlan(plan) = &checked.plan else {
        panic!("a retained unit without a plan")
    };
    REORDERED.with(|seen| seen.borrow_mut().push(plan.clone()));
}

/// tests/test_execution_compiled_families.py::test_reordered_composite_reverse_match_replays_with_authored_order
///
/// The replay half (`replayed`; postgres and mysql, selected and retained, the 5 variants): the
/// selected source emitted from its project, the retained one built as `proof_artifact` builds it
/// (`join_witness`'s project; the `verify_logical_export` spy captures the retained unit's checked
/// plan), the build, its load and the candidate's SQL. Then, against the source plan (selected:
/// the artifact's; retained: the captured one): as many aggregate evidences as joined
/// aggregations and as many risks, the evidence forges refused; retained: no selected single
/// match, the source's second JOIN's request and the compiled request at the region's last JOIN
/// both `LEGAL_UNPROVED`, unproved, needing enforcement; the live and replayed orphan-free
/// dependencies have the same factor positions, `((0,), (1,))` only for the proved variants
/// (`reordered`, `duplicates`); one grain linkage whose closure is the region's active grain,
/// without multiplicity exposures.
#[test]
fn test_reordered_composite_reverse_match_replays_with_authored_order() {
    use std::sync::Arc;

    use pietto_emit::_project::forge_hooks::patch;
    use pietto_plan::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as Source;
    use pietto_project_base::_project::project_compiled_schema::{Address, Value as V};
    use pietto_project_core::_project::project_grain::{
        ProjectGrainDependencyFact, ProjectGrainFactorIdentity as Identity,
    };
    use pietto_project_core::_project::project_joined_aggregation::{
        compiled_orphan_free_dependencies, orphan_free_dependencies,
    };
    use pietto_project_core::_project::project_single_match::ProjectSingleMatchState;

    use crate::forge_l5fp_plan1::lane::{evidence_forges_refused, get};

    type Spy = fn(
        &pietto_project_base::_project::project_compiled_schema::Description,
        &pietto_ast::ast_nodes::Ast,
        &pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification,
        &indexmap::IndexMap<usize, Address>,
    );
    type Signature = Vec<(Vec<usize>, Vec<usize>)>;
    // `signature(dependencies, grain)`: each dependency's factor positions in the grain.
    let signature = |dependencies: &[Arc<ProjectGrainDependencyFact>], factors: &[&Identity]| {
        let position = |f: &Identity| factors.iter().position(|g| *g == f).expect("a factor");
        (dependencies.iter())
            .map(|d| {
                (
                    d.determinants.iter().map(position).collect(),
                    d.dependents.iter().map(position).collect(),
                )
            })
            .collect::<Signature>()
    };

    REORDERED.with(|seen| seen.borrow_mut().clear());
    let counts = {
        let _spy = patch("verification.verify_logical_export", reordered_spy as Spy);
        replayed(
            "test_reordered_composite_reverse_match_replays_with_authored_order",
            None,
        )
    };
    // Selected cases emit `_compare`'s candidate, then `_compare_refinement`'s; retained ones one.
    assert_eq!(
        (counts.cases, counts.sources.len(), counts.emitted.len()),
        (20, 20, 30),
        "{counts:?}"
    );
    let mut candidates = Vec::new();
    for (i, params) in counts.emitted_params.iter().enumerate() {
        let seen = counts.emitted_params[..i]
            .iter()
            .any(|p| format!("{p:?}") == format!("{params:?}"));
        if !seen {
            candidates.push((counts.emitted[i].clone(), params));
        }
    }
    let mut references = REORDERED.with(|seen| seen.take()).into_iter();
    for ((candidate, params), source) in candidates.iter().zip(&counts.sources) {
        let at = format!("{params:?}");
        let retained = text(get(params, "retained")) == "True";
        let variant = text(get(params, "variant"));
        let proved = matches!(variant.trim_matches('\''), "reordered" | "duplicates");
        assert_eq!(source.status, "VERIFIED", "{at}");
        let live = source.artifact.clone().expect("a VERIFIED source");
        let base = live.base().expect("an artifact");
        let plan = candidate.request.plan();
        let reference = if retained {
            assert_eq!(candidate.rendered.sql, base.rendered.sql, "{at}");
            assert_eq!(
                candidate.parameter_uses.len(),
                base.parameter_uses.len(),
                "{at}"
            );
            assert!(plan.single_matches.is_empty(), "{at}");
            assert!(!plan.all_single_matches.is_empty(), "{at}");
            references
                .next()
                .expect("one checked plan per retained build")
        } else {
            base.request.plan().expect("a plan")
        };
        // `_compare_aggregate_evidence(reference, replay.request.plan)`.
        let joined: Vec<_> = (reference.aggregations.iter())
            .filter_map(|a| match &a.authority.source {
                Source::ProjectConcreteJoinedAggregation(joined) => Some(joined.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(plan.aggregate_evidence.len(), joined.len(), "{at}");
        assert_eq!(
            plan.aggregate_risks.len(),
            reference.aggregate_risks.len(),
            "{at}"
        );
        evidence_forges_refused(&at, plan);
        let [source_aggregate] = &joined[..] else {
            panic!("{at}: one joined aggregation")
        };
        let [evidence] = &plan.aggregate_evidence[..] else {
            panic!("{at}: one aggregate evidence")
        };
        if retained {
            let boundary = &(evidence.region.joins.last().expect("a join").record()).address;
            let sources: Vec<_> = (base.request.verification.completed)
                .single_matches
                .entries
                .iter()
                .filter(|a| a.request.r#use.identity.join_position == 2)
                .collect();
            let [source_request] = &sources[..] else {
                panic!("{at}: one source request at join 2")
            };
            let compiled: Vec<_> = (plan.all_single_matches.iter())
                .filter(|o| {
                    matches!(o.request.r#use.get("boundaries"),
                        Ok(V::Tuple(items)) if items.len() == 1 && items[0].address() == Some(boundary))
                })
                .map(|o| &o.assessment)
                .collect();
            let [compiled_request] = &compiled[..] else {
                panic!("{at}: one compiled request at the last join")
            };
            assert_eq!(source_request.state, ProjectSingleMatchState::LegalUnproved);
            assert!(source_request.proofs.is_empty(), "{at}");
            assert!(source_request.downstream_enforcement_required, "{at}");
            assert_eq!(
                compiled_request.state,
                ProjectSingleMatchState::LegalUnproved
            );
            assert!(compiled_request.proofs.is_empty(), "{at}");
            assert!(compiled_request.downstream_enforcement_required(), "{at}");
        }
        let [occurrence] = &source_aggregate.aggregates[..] else {
            panic!("{at}: one occurrence")
        };
        let Ok(V::Tuple(values)) = evidence.stage.record().get("values") else {
            panic!("{at}: values")
        };
        let [value] = &values[..] else {
            panic!("{at}: one value")
        };
        let arguments = match plan.ir.completed.root.records[value.address().expect("a value")]
            .get("arguments")
        {
            Ok(V::Tuple(items)) => (items.iter())
                .map(|a| a.address().expect("an argument").clone())
                .collect::<Vec<Address>>(),
            other => panic!("{at}: arguments {other:?}"),
        };
        let old = orphan_free_dependencies(&base.arena, occurrence);
        let new = compiled_orphan_free_dependencies(
            &*plan.ir,
            &evidence.region,
            &evidence.stage,
            &arguments,
        );
        let source_region = source_aggregate
            .input_filter
            .joined_semantics
            .multifact_region();
        let old_grain = &source_region.final_properties.relational.grain;
        let new_grain = &evidence.region.final_properties.grain;
        let old_factors: Vec<_> = old_grain.factors.iter().map(|f| &f.identity).collect();
        let new_factors: Vec<_> = new_grain.factors.iter().map(|f| &f.identity).collect();
        let expected: Signature = if proved {
            vec![(vec![0], vec![1])]
        } else {
            Vec::new()
        };
        assert_eq!(signature(&old, &old_factors), expected, "{at}: live");
        assert_eq!(signature(&new, &new_factors), expected, "{at}: replayed");
        let [linkage] = &evidence.grain_linkages[..] else {
            panic!("{at}: one grain linkage")
        };
        assert!(linkage.closure.factors == new_grain.active, "{at}");
        assert!(linkage.multiplicity_exposures.is_empty(), "{at}");
    }
    assert!(
        references.next().is_none(),
        "one checked plan per retained build"
    );
}
