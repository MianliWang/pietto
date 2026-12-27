//! `inspect_project_sql_emission` against the oracle: every VERIFIED PostgreSQL/MySQL emission of
//! every owner of the projects in `verification_mutants.jsonl` (its files and policy); the
//! oracle facts are `tools/emit3/dump_inspection.py` (191f0eed): repr, ranges (count and digest),
//! column types, parameter-token positions, `ranges_of` origin entries and the plan scope, `at`.
//! One record is kept by hand: the JOIN of `W_join_values/left_marker/mysql` fills values with NULL.
//! The queries of `O_result_sharing/order_limit_self_join` and `S_set_boundaries/distinct_operand`,
//! which read a relation that MySQL stores twice, are dropped: each read now selects all rows of that
//! relation by its name, which this record does not hold.
//! So is `V_join_nullsafe/inner_nulls/postgres`, whose `same_value` JOIN PostgreSQL now writes by `=`.
//! The fixtures' MySQL facts hold the statement's optimizer hint and the names of shared windows, added
//! by hand.

use std::collections::HashMap;
use std::path::PathBuf;

use pietto_emit::_project::project_sql_emission_ast::RowColumn;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionColumn, InspectionReference, InspectionRequest,
    inspect_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_joins::JoinOutput;
use pietto_emit::_project::project_sql_emission_rendering::Subject;
use pietto_emit::py::{
    EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome,
    ResultColumnOrResultGroupColumn as R, SQLColumnOrSQLLiteralColumn as C,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

/// The project branch never calls the compiled emission check (pietto-compiled implements it).
struct ProjectOnly;
impl pietto_emit::ports::CompiledEmissionCheck for ProjectOnly {
    fn verify_compiled_emission(
        &self,
        _: &std::sync::Arc<
            pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase,
        >,
        _: &std::sync::Arc<
            pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission,
        >,
    ) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError> {
        unreachable!("a project inspection")
    }
}

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("not an int")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array")
    };
    items
}

fn ints(value: &Value) -> Vec<i64> {
    items(value).iter().map(int).collect()
}

fn positions(length: usize, count: usize) -> Vec<usize> {
    (0..length)
        .step_by((length / count).max(1))
        .take(count)
        .collect()
}

fn fnv(text: &str) -> String {
    let mut value: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in text.bytes() {
        value = (value ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
    }
    format!("{value:016x}")
}

/// `type(column).__name__`.
fn type_name(column: &InspectionColumn) -> &'static str {
    match column {
        InspectionColumn::Select(C::SQLColumn(_)) => "SQLColumn",
        InspectionColumn::Select(C::SQLLiteralColumn(_)) => "SQLLiteralColumn",
        InspectionColumn::Row(column) => match column {
            RowColumn::Carry(_) => "RowCarryColumn",
            RowColumn::Value(_) => "RowValueColumn",
            RowColumn::AggregateKey(_) => "AggregateKeyColumn",
            RowColumn::AggregateProjection(_) => "AggregateProjectionColumn",
            RowColumn::AggregateValue(_) => "AggregateValueColumn",
            RowColumn::Window(_) => "WindowColumn",
            RowColumn::WindowProjection(_) => "WindowProjectionColumn",
            RowColumn::Collect(_) => "CollectColumn",
            RowColumn::ResultGroup(_) => "ResultGroupColumn",
        },
        InspectionColumn::Result(R::ResultColumn(_)) => "ResultColumn",
        InspectionColumn::Result(R::ResultGroupColumn(_)) => "ResultGroupColumn",
        InspectionColumn::Join(JoinOutput::Column(_)) => "JoinColumn",
        InspectionColumn::Join(JoinOutput::Withheld(_)) => "WithheldPort",
        InspectionColumn::Join(JoinOutput::Group(_)) => "ResultGroupColumn",
        InspectionColumn::Set(_) => "SetColumn",
        InspectionColumn::Values(_) => "ValuesOutputColumn",
    }
}

#[test]
fn inspections_match_the_oracle() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let projects: HashMap<String, Value> =
        std::fs::read_to_string(fixtures.join("verification_mutants.jsonl"))
            .expect("projects")
            .lines()
            .map(|line| {
                let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
                (s(get(&record, "project")), record)
            })
            .collect();
    let data = std::fs::read_to_string(fixtures.join("inspection.jsonl")).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("inspection");
    let _ = std::fs::remove_dir_all(&base);
    let (mut artifacts, mut failures) = (0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        let source = &projects[&project];
        let root = base.join(number.to_string());
        let family = s(get(source, "family"));
        let Value::Object(files) = get(source, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            let text = crate::recorded_orders::source(&s(text), family == "mysql");
            std::fs::write(&file, text).expect("file");
        }
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            failures.push(format!("{project}: no emission context"));
            continue;
        };
        for want in items(get(&record, "artifacts")) {
            artifacts += 1;
            let owner = usize::try_from(int(get(want, "owner"))).expect("owner");
            let Outcome::EmissionOutcome(outcome) =
                _emit_owner(&context, &context.owners[owner], &family, policy, false)
            else {
                failures.push(format!("{project} owner {owner}: not an emission outcome"));
                continue;
            };
            let Some(artifact) = outcome.artifact.clone() else {
                failures.push(format!("{project} owner {owner}: {}", outcome.status));
                continue;
            };
            let request = artifact.base().expect("an exact artifact").request.clone();
            let view = inspect_project_sql_emission(
                &InspectionArtifact::Project(artifact),
                &InspectionRequest::Project(request.clone()),
                &ProjectOnly,
            )
            .expect("inspection");
            let ranges: String = view
                .ranges
                .iter()
                .map(|r| {
                    let counts: Vec<String> =
                        r.origins.iter().map(|(_, a)| a.len().to_string()).collect();
                    format!(
                        "{}|{}|{}|{}|{}\n",
                        r.kind,
                        r.role,
                        r.start,
                        r.end,
                        counts.join(",")
                    )
                })
                .collect();
            let of = |reference: InspectionReference| -> Vec<i64> {
                let found = view.ranges_of(&reference).expect("ranges_of");
                found.iter().map(|r| r.position).collect()
            };
            let entries = &request.source_map.source_map.indexes.origins;
            let scope = Subject::Scope(request.plan().expect("plan").scope.clone());
            let found = (
                view.__repr__(),
                (view.ranges.len() as i64, fnv(&ranges)),
                view.columns.iter().map(type_name).collect::<Vec<_>>(),
                view.parameter_uses
                    .iter()
                    .map(|(_, r)| r.position)
                    .collect::<Vec<_>>(),
                entries
                    .values()
                    .take(8)
                    .map(|e| of(InspectionReference::Entry(e.clone())))
                    .collect::<Vec<_>>(),
                of(InspectionReference::Subject(scope)),
                positions(view.sql.len(), 8)
                    .into_iter()
                    .map(|p| view.at(p as i64).expect("at").len() as i64)
                    .collect::<Vec<_>>(),
            );
            let expected = (
                s(get(want, "repr")),
                {
                    let pair = items(get(want, "ranges"));
                    (int(&pair[0]), s(&pair[1]))
                },
                items(get(want, "columns"))
                    .iter()
                    .map(s)
                    .collect::<Vec<_>>(),
                ints(get(want, "parameters")),
                items(get(want, "origins"))
                    .iter()
                    .map(ints)
                    .collect::<Vec<_>>(),
                ints(get(want, "scope")),
                ints(get(want, "at")),
            );
            let found_columns: Vec<String> = found.2.iter().map(|c| (*c).to_owned()).collect();
            let found = (
                found.0,
                found.1,
                found_columns,
                found.3,
                found.4,
                found.5,
                found.6,
            );
            if found != expected {
                failures.push(format!(
                    "{project} owner {owner}:\n  want {expected:?}\n  got  {found:?}"
                ));
            }
        }
    }
    eprintln!(
        "inspection: {artifacts} artifacts, {} different",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
