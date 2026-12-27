//! Lane helpers: the recorded emission inputs of `_compare` (`stage2/prep/l5fp-plan1/
//! record_compare.py`, compacted by
//! `compact_compare.py`) and the replay `_compare` checks.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::EmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::CompiledSQLPlan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_compiled_sql_plan;
use pietto_project_base::_project::project_compiled_schema::{
    SchemaError, VERSIONS, Value as CompiledValue,
};
use pietto_project_core::_project::module_catalog::occ_def_name;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

use crate::common::Exec;
use crate::recorded_orders;

pub fn get<'a>(json: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = json else {
        panic!("not an object")
    };
    (pairs.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no {key}"))
}

pub fn text(json: &Json) -> String {
    match json {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

pub fn int(json: &Json) -> usize {
    match json {
        Json::Int(i) => i.decimal_unlimited().parse().expect("usize"),
        other => panic!("not an int: {other:?}"),
    }
}

pub fn list(json: &Json) -> &[Json] {
    match json {
        Json::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

/// One recorded `_compare(artifact)` call: the emitted project and the oracle's results.
pub struct Case {
    pub files: Vec<(String, String)>,
    pub contract: String,
    pub policy: ProjectSQLLiteralPolicy,
    pub sql: String,
    pub evidence: usize,
    pub risks: usize,
    pub parameter_uses: usize,
}

/// The recorded `_compare` calls of every parameter case of `function`.
pub fn cases(function: &str) -> Vec<Case> {
    static FIXTURE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let raw = FIXTURE.get_or_init(|| {
        use std::io::Read;
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/forge_l5fp_plan1/compare.json.gz");
        let file = std::fs::File::open(path).expect("compare.json.gz");
        let mut text = String::new();
        (flate2::read::GzDecoder::new(file).read_to_string(&mut text)).expect("gzip");
        text
    });
    let json = loads(&PyStr::from(raw.as_str()), &mut Hooks::default()).expect("json");
    let contracts: Vec<String> = list(get(&json, "contracts")).iter().map(text).collect();
    let files: Vec<(String, String)> = (list(get(&json, "files")).iter())
        .map(|pair| (text(&list(pair)[0]), text(&list(pair)[1])))
        .collect();
    (list(get(get(&json, "functions"), function)).iter())
        .map(|case| {
            let policy = match text(get(case, "policy")).as_str() {
                "preserve_literals" => ProjectSQLLiteralPolicy::PreserveLiterals,
                "bind_safe_literals" => ProjectSQLLiteralPolicy::BindSafeLiterals,
                other => panic!("policy {other}"),
            };
            Case {
                files: (list(get(case, "files")).iter())
                    .map(|i| files[int(i)].clone())
                    .collect(),
                contract: contracts[int(get(case, "contract"))].clone(),
                policy,
                sql: text(get(case, "sql")),
                evidence: int(get(case, "evidence")),
                risks: int(get(case, "risks")),
                parameter_uses: int(get(case, "parameter_uses")),
            }
        })
        .collect()
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub fn family(case: &Case) -> &'static str {
    if (case.contract.replace(' ', "")).contains(r#""family":"mysql""#) {
        "mysql"
    } else {
        "postgres"
    }
}

/// The case's project, with 0.2.3's place of None spelled in its orders, and its contract under
/// `CARGO_TARGET_TMPDIR`, unique per call.
pub fn project(case: &Case) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge-l5fp-plan1-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    let mysql = family(case) == "mysql";
    for (name, text) in &case.files {
        let path = root.join(name);
        let text = if name.ends_with(".pietto") {
            &recorded_orders::source(text, mysql)
        } else {
            text
        };
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(path, text).expect("file");
    }
    std::fs::write(root.join("l5fp-contract.json"), &case.contract).expect("contract");
    root
}

/// `_pietto_sql_emission.build_case`'s artifact (or the CLI's): the one owner named `result`.
pub fn original(case: &Case) -> Arc<pietto_emit::_project::project_sql_emission::EmissionOutcome> {
    let root = project(case);
    let Ok(context) = _prepare_emission_context(&root, &"l5fp-contract.json".into()) else {
        panic!("no emission context")
    };
    let owners: Vec<_> = (context.owners.iter())
        .filter(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
        .collect();
    assert_eq!(owners.len(), 1, "probe selection is not unique");
    let Outcome::EmissionOutcome(outcome) =
        _emit_owner(&context, owners[0], family(case), case.policy, false)
    else {
        panic!("not an emission outcome")
    };
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    let _ = std::fs::remove_dir_all(&root);
    outcome
}

/// The shell's `supported_compatibility()`.
pub fn supported() -> Vec<CompiledValue> {
    (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect()
}

/// `build_compiled(artifact)`, then `emit_compiled(root, fixed values)`.
pub fn replay(
    artifact: &EmissionArtifactBase,
) -> Arc<pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase> {
    let root = build_compiled(
        &artifact.arena,
        artifact,
        None,
        None,
        &Exec,
        supported(),
        Arc::new(DescriptionCheckImpl(Exec)),
    )
    .unwrap_or_else(|error| match error {
        SchemaError::Compiled(error) => panic!("build_compiled: {}", error.0),
        SchemaError::Python(name) => panic!("build_compiled: {name}"),
        SchemaError::Raised(name, text) => panic!("build_compiled: {name} {text}"),
    });
    let values: Vec<PyValue> = (artifact.fixed_values.iter())
        .map(|f| (&f.value).into())
        .collect();
    let (candidate, _) =
        emit_compiled(&root, &values, None, &Exec).unwrap_or_else(|_| panic!("emit_compiled"));
    candidate
}

/// A field-for-field copy (the base `dataclasses.replace` starts from; the plan is not `Clone`).
pub fn copy_plan(p: &CompiledSQLPlan) -> CompiledSQLPlan {
    CompiledSQLPlan {
        proven: Default::default(),
        ir: p.ir.clone(),
        scope: p.scope,
        references: p.references.clone(),
        definitions: p.definitions.clone(),
        sources: p.sources.clone(),
        ports: p.ports.clone(),
        exports: p.exports.clone(),
        expressions: p.expressions.clone(),
        expression_identities: p.expression_identities.clone(),
        literal_policy: p.literal_policy,
        literal_sites: p.literal_sites.clone(),
        literal_slots: p.literal_slots.clone(),
        fixed_envelope: p.fixed_envelope.clone(),
        parameter_uses: p.parameter_uses.clone(),
        single_matches: p.single_matches.clone(),
        single_match_proofs: p.single_match_proofs.clone(),
        all_single_matches: p.all_single_matches.clone(),
        all_single_match_proofs: p.all_single_match_proofs.clone(),
        aggregate_evidence: p.aggregate_evidence.clone(),
        aggregate_risks: p.aggregate_risks.clone(),
        window_policies: p.window_policies.clone(),
        semantic_references: p.semantic_references.clone(),
        parameters: p.parameters.clone(),
        collects: p.collects.clone(),
        unnests: p.unnests.clone(),
    }
}

/// `_compare(artifact)` of every recorded case of `function`: the original emits the oracle's
/// SQL, its compiled replay renders the same SQL with as many parameter uses, its compiled plan
/// carries the oracle's aggregate evidence and risks, and (when the plan has joined aggregates)
/// `verify_compiled_sql_plan` refuses the plan without its evidence or without its last risk.
///
/// Not ported here: the R2 refinement half (`_compare_refinement`, pietto-exec's) and the
/// structural comparisons of columns, properties and requirements (the replay's own tests).
pub fn compare(function: &str) {
    let cases = cases(function);
    assert!(!cases.is_empty(), "{function}: no recorded case");
    for (index, case) in cases.iter().enumerate() {
        let at = format!("{function}[{index}]");
        let outcome = original(case);
        let artifact = (outcome.artifact.as_ref())
            .and_then(|a| a.base())
            .expect("artifact");
        assert_eq!(
            String::from_utf8_lossy(&artifact.rendered.sql),
            case.sql,
            "{at}: emitted SQL"
        );
        let candidate = replay(artifact);
        assert_eq!(
            candidate.rendered.sql, artifact.rendered.sql,
            "{at}: replay"
        );
        assert_eq!(candidate.parameter_uses.len(), case.parameter_uses, "{at}");
        assert_eq!(artifact.parameter_uses.len(), case.parameter_uses, "{at}");
        let plan = candidate.request.plan();
        assert_eq!(
            plan.aggregate_evidence.len(),
            case.evidence,
            "{at}: evidence"
        );
        assert_eq!(plan.aggregate_risks.len(), case.risks, "{at}: risks");
        if case.evidence == 0 {
            continue;
        }
        evidence_forges_refused(&at, plan);
    }
}

/// `_compare_aggregate_evidence`'s forges of a compiled plan with joined aggregate evidence:
/// `verify_compiled_sql_plan` refuses it without its evidence or without its last risk.
pub fn evidence_forges_refused(at: &str, plan: &CompiledSQLPlan) {
    let port = pietto_emit::ports::CompletionPortImpl;
    let refused = |forged: CompiledSQLPlan| {
        // `pytest.raises(ValueError)`: a CompiledError (a ValueError) or a ValueError.
        match verify_compiled_sql_plan(&port, &Arc::new(forged)) {
            Ok(_) => false,
            Err(SchemaError::Compiled(_)) => true,
            Err(SchemaError::Python(name) | SchemaError::Raised(name, _)) => {
                name.starts_with("ValueError")
            }
        }
    };
    // Control (not in Python): the unforged copy verifies, so each refusal is the forge's.
    assert!(!refused(copy_plan(plan)), "{at}: control");
    let mut forged = copy_plan(plan);
    forged.aggregate_evidence = Vec::new();
    assert!(refused(forged), "{at}: aggregate_evidence=()");
    let mut forged = copy_plan(plan);
    forged.aggregate_risks.pop();
    assert!(refused(forged), "{at}: aggregate_risks[:-1]");
}
