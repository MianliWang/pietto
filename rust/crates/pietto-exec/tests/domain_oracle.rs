//! `_domain`, `_bounds` and `_measure` of `project_execution_nested` against the oracle over the
//! VERIFIED emissions of the corpus projects that use collect or unnest (copied in-crate from
//! `baseline/corpus/inputs/project` to `tests/fixtures/corpus`), each with its general output on a
//! `postgres_rows` request; the oracle facts are `tools/exec2/dump_domain.py` (191f0eed).

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{Producer, Unit};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    ExecutionLimits, ExecutionRequest, PostgresAccess, results_raised,
};
use pietto_exec::_project::project_execution_nested::{
    _bounds, _domain, _measure, _queries, CollectionDomain,
};
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PostgresAccessOrMySQLAccess,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

const COUNTS: [i64; 6] = [0, 1, 3, 16, 64, 1000];
const TEXTS: [i64; 4] = [0, 1, 64, 256];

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

fn int(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn ints(values: &[i64]) -> Value {
    Value::Array(values.iter().map(|v| int(*v)).collect())
}

fn int_of(value: &Value) -> i64 {
    let Value::Int(i) = value else {
        panic!("not an int: {value:?}")
    };
    i.decimal_unlimited().parse().expect("i64")
}

fn ints_of(value: &Value) -> Vec<i64> {
    let Value::Array(items) = value else {
        panic!("not a list: {value:?}")
    };
    items.iter().map(int_of).collect()
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn error(raised: &Raised) -> Value {
    text(&format!("{}:{}", raised.class, raised.message))
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

fn class(producer: &Producer) -> &'static str {
    match producer {
        Producer::Unit(Unit::Row(_)) => "RowBody",
        Producer::Unit(Unit::Result(_)) => "RowResultBody",
        Producer::Unit(Unit::Join(_)) => "JoinBody",
        Producer::Unit(Unit::Set(_)) => "SetBody",
        Producer::Unit(Unit::Values(_)) => "ValuesBody",
        Producer::Source(_) => "BoundSource",
        Producer::Unnest(_) => "UnnestRows",
    }
}

/// The dump's rendering of a domain (sorted keys).
fn render(artifact: &Artifact, domain: &CollectionDomain) -> Value {
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a project artifact")
    };
    let sources = &base.request.sources;
    let collects = &base.request.plan().expect("a plan").collects;
    let index = |source: &Arc<BoundSource>| {
        int(sources
            .iter()
            .position(|s| Arc::ptr_eq(s, source))
            .expect("a source") as i64)
    };
    let indexes = |items: &[Arc<BoundSource>]| Value::Array(items.iter().map(index).collect());
    let groups = (domain.groups.iter())
        .map(|g| {
            let collect = (collects.iter())
                .position(|c| g.collect.is(c))
                .expect("a plan collect");
            Value::Array(vec![
                int(collect as i64),
                Value::Array(g.columns.iter().map(|c| text(&c.name)).collect()),
                text(class(&g.producer)),
            ])
        })
        .collect();
    let expansions = (domain.expansions.iter())
        .map(|join| {
            let Producer::Unnest(rows) = &join.inputs.1.producer else {
                panic!("an expansion")
            };
            let collect = rows.unnest.project().collect.clone();
            let group = (domain.groups.iter())
                .position(|g| Arc::ptr_eq(&g.collect.project().r#ref, &collect))
                .expect("a group");
            Value::Array(vec![
                int(group as i64),
                text(class(&join.inputs.0.producer)),
            ])
        })
        .collect();
    let fields = (domain.text_fields.iter())
        .map(|f| {
            let (i, j) = (sources.iter().enumerate())
                .find_map(|(i, s)| {
                    s.fields
                        .iter()
                        .position(|g| Arc::ptr_eq(g, f))
                        .map(|j| (i, j))
                })
                .expect("a source field");
            ints(&[i as i64, j as i64])
        })
        .collect();
    object(vec![
        ("children", indexes(&domain.child_sources)),
        ("count", indexes(&domain.count_sources)),
        ("expansions", Value::Array(expansions)),
        ("groups", Value::Array(groups)),
        ("parents", indexes(&domain.parent_sources)),
        ("retained", ints(&domain.retained)),
        ("text_fields", Value::Array(fields)),
    ])
}

/// One scenario as the dump renders it (sorted keys).
fn scenario(
    domain: &CollectionDomain,
    limits: &ExecutionLimits,
    counts: &[i64],
    children: Option<&[i64]>,
    widths: &[i64],
) -> Value {
    let caps = match _queries(domain, limits) {
        Ok((_, caps)) => caps,
        Err(e) => return object(vec![("caps", error(&Raised::from(e)))]),
    };
    let bounds = _bounds(domain, limits, counts).map_err(Raised::from);
    let mut out = vec![
        ("caps", ints(&caps)),
        (
            "children",
            match &bounds {
                Ok((_, children)) => ints(children),
                Err(e) => error(e),
            },
        ),
        ("counts", ints(counts)),
    ];
    let given = match (children, &bounds) {
        (Some(children), _) => children.to_vec(),
        (None, Ok((_, children))) => children.clone(),
        (None, Err(_)) => return object(out),
    };
    out.push(("given_children", ints(&given)));
    out.push((
        "measure",
        match _measure(domain, limits, counts, &given, widths) {
            Ok((row, batch, total)) => ints(&[row, batch, total]),
            Err(e) => error(&e),
        },
    ));
    out.push(("text", ints(widths)));
    object(out)
}

fn facts(artifact: &Artifact) -> Vec<(String, Value, Value)> {
    let held = artifact.held();
    let output = match pietto_results::_project::project_result_output::prepare_output(&held, None)
    {
        Ok(output) => output,
        Err(e) => return vec![("output".into(), error(&results_raised(e)), Value::Null)],
    };
    let request = ExecutionRequest {
        artifact: artifact.clone(),
        contract: Some(output.contract.clone()),
        access: PostgresAccessOrMySQLAccess::PostgresAccess(Arc::new(PostgresAccess {
            host: String::new(),
            port: 0,
            database: String::new(),
            user: String::new(),
            password: String::new(),
            sslmode: String::new(),
            ca_file: None,
        })),
        limits: Arc::new(ExecutionLimits::default()),
        isolation: String::new(),
        source_requirement: None,
        binding: None,
        projection: None,
        output: Some(output),
        mysql_deployment: None,
        route: "postgres_rows".to_owned(),
        postgres_adbc_deployment: None,
        postgres_deployment: None,
    };
    let domain = match _domain(&request) {
        Ok(Some(domain)) => domain,
        Ok(None) => return vec![("domain".into(), Value::Null, Value::Null)],
        Err(e) => return vec![("domain".into(), error(&e), Value::Null)],
    };
    let mut out = vec![("domain".into(), render(artifact, &domain), Value::Null)];
    let limits = [
        ExecutionLimits::default(),
        ExecutionLimits {
            batch_rows: 2,
            batch_bytes: 4096,
            max_rows: 8,
            max_bytes: 16384,
            ..ExecutionLimits::default()
        },
        ExecutionLimits {
            batch_rows: 256,
            batch_bytes: 300,
            max_rows: 100,
            max_bytes: 1000,
            ..ExecutionLimits::default()
        },
    ];
    let widths = domain.text_fields.len();
    let mut base = None;
    for (index, limit) in limits.iter().enumerate() {
        for k in 0..4 {
            let name = format!("{index}/{k}");
            let Ok((_, caps)) = _queries(&domain, limit) else {
                out.push((name, scenario(&domain, limit, &[], None, &[]), Value::Null));
                continue;
            };
            let counts: Vec<i64> = (caps.iter().enumerate())
                .map(|(i, cap)| COUNTS[(i + k) % 6].min(cap - 1))
                .collect();
            let text: Vec<i64> = (0..widths).map(|j| TEXTS[(j + k) % 4]).collect();
            let got = scenario(&domain, limit, &counts, None, &text);
            if index == 0 && k == 1 {
                base = Some(got.clone());
            }
            out.push((name, got, Value::Null));
        }
    }
    let base = base.expect("scenario 0/1");
    if get(&base, "measure").is_some() {
        let counts = ints_of(get(&base, "counts").expect("counts"));
        let children = ints_of(get(&base, "given_children").expect("children"));
        let text = ints_of(get(&base, "text").expect("text"));
        let mut variants = Vec::new();
        if let Some((first, rest)) = children.split_first() {
            variants.push(("child", [&[first + 1], rest].concat(), text.clone()));
        }
        if let Some((_, rest)) = text.split_first() {
            variants.push(("wide", children.clone(), [&[257], rest].concat()));
            variants.push(("short", children.clone(), rest.to_vec()));
        }
        for (name, given, widths) in variants {
            out.push((
                format!("0/{name}"),
                scenario(&domain, &limits[0], &counts, Some(&given), &widths),
                Value::Null,
            ));
        }
    }
    out
}

#[test]
fn domain_and_measure_match_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let corpus = manifest.join("tests/fixtures/corpus/project");
    let data =
        std::fs::read_to_string(manifest.join("tests/fixtures/domain.jsonl")).expect("fixture");
    // 0.2.3 gave a collection's bounds the label of the source check's.
    let data = data.replace(
        "POSTGRES_SOURCE_RESOURCE_LIMIT",
        "COLLECTION_RESOURCE_LIMIT",
    );
    let (mut artifacts, mut checks, mut failures) = (0, 0, Vec::new());
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project").expect("project"));
        let owner = int_of(get(&record, "owner").expect("owner")) as usize;
        let family = project.rsplit('/').next().expect("family").to_owned();
        let Ok(context) =
            _prepare_emission_context(&corpus.join(&project), &"contract.json".into())
        else {
            panic!("{project}: no emission context")
        };
        let Outcome::EmissionOutcome(outcome) = _emit_owner(
            &context,
            &context.owners[owner],
            &family,
            ProjectSQLLiteralPolicy::PreserveLiterals,
            false,
        ) else {
            panic!("{project} owner {owner}: not an emission outcome")
        };
        let artifact =
            Artifact::EmissionArtifact(outcome.artifact.clone().expect("a verified artifact"));
        artifacts += 1;
        let mut wants: Vec<(String, Value)> = Vec::new();
        for key in ["output", "domain"] {
            if let Some(value) = get(&record, key) {
                wants.push((key.to_owned(), value.clone()));
            }
        }
        if let Some(Value::Array(scenarios)) = get(&record, "scenarios") {
            for item in scenarios {
                let Value::Array(item) = item else {
                    panic!("scenario")
                };
                let k = match &item[1] {
                    Value::Str(name) => name.as_str().expect("UTF-8").to_owned(),
                    other => int_of(other).to_string(),
                };
                wants.push((format!("{}/{k}", int_of(&item[0])), item[2].clone()));
            }
        }
        let got = facts(&artifact);
        if got.len() != wants.len() {
            failures.push(format!(
                "{project} {owner}: {} facts, want {}",
                got.len(),
                wants.len()
            ));
            continue;
        }
        for ((name, got, _), (want_name, want)) in got.iter().zip(&wants) {
            checks += 1;
            if name != want_name || format!("{got:?}") != format!("{want:?}") {
                failures.push(format!(
                    "{project} {owner} {name}:\n  got  {got:?}\n  want {want_name} {want:?}"
                ));
            }
        }
    }
    eprintln!(
        "{artifacts} artifacts, {checks} checks, {} failures",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} of {checks} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(5)].join("\n")
    );
    assert!(
        artifacts >= 16 && checks >= 200,
        "{artifacts} artifacts, {checks} checks"
    );
}
