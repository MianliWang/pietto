//! `tests/test_project_verification_scope.py`: the compiled-input rows (fixture `ordinary`: the
//! postgres rows probe template, `build_compiled`, `_load`).
use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan_requirements::{
    CompiledRequirementReport, verify_compiled_requirement_inputs,
    verify_compiled_requirement_report,
};
use pietto_project_base::_project::project_compiled_schema::{
    CompiledError, Records, ScalarValue, SchemaError, Value, fields_of,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pyvalue::PyStr;

type Built = Arc<CompiledProjectInput>;

/// `ordinary`: `build_compiled(template(tmp).artifact)`.
fn ordinary() -> Built {
    compiled(&crate::forge::template().artifact, None, None)
}

/// `build_compiled(artifact, guarded=, refinement=)`.
fn compiled(
    artifact: &pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
    guarded: Option<&Arc<pietto_exec::_project::project_guard_preparation::GuardedPreparation>>,
    refinement: Option<&Arc<pietto_exec::_project::project_refinement::RefinedQuery>>,
) -> Built {
    let pietto_exec::py::ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    build_compiled(
        &base.arena,
        base,
        guarded,
        refinement,
        &ExecArtifactPortImpl,
        crate::forge::supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .unwrap_or_else(|_| panic!("build_compiled"))
}

/// `_load(built)`: another root of the same description.
fn load(built: &Built) -> Arc<CompiledProjectInput> {
    CompiledProjectInput::new(
        built.description.clone(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .unwrap_or_else(|_| panic!("a root"))
}

/// `tuple(v.value for v in original.artifact.fixed_values)`: each slot's literal value.
fn values(root: &CompiledProjectInput) -> Vec<PyValue> {
    (root.description.records())
        .filter(|record| record.address.kind == "slot")
        .map(|slot| {
            let literal = (slot.get("literal").expect("literal").address()).expect("address");
            match root.records[literal].get("value").expect("value") {
                Value::Scalar(scalar) => match &scalar.value {
                    ScalarValue::Bool(b) => PyValue::Bool(*b),
                    ScalarValue::Int(i) => PyValue::Int(pyvalue::PyInt::from(*i)),
                    ScalarValue::Float(f) => PyValue::Float(*f),
                    ScalarValue::Decimal(_) => unreachable!("no slot holds a Decimal"),
                    ScalarValue::Str(t) => PyValue::Str(PyStr::from(t.as_str())),
                },
                other => panic!("slot value {other:?}"),
            }
        })
        .collect()
}

fn category<T>(result: Result<T, SchemaError>) -> String {
    match result {
        Err(SchemaError::Compiled(CompiledError(category))) => category,
        Err(SchemaError::Python(kind) | SchemaError::Raised(kind, _)) => kind.to_owned(),
        Ok(_) => "accepted".to_owned(),
    }
}

/// tests/test_project_verification_scope.py::test_damaged_requirement_indexes_report_the_index_category
///
/// Python's `ValueError("COMPILED_REQUIREMENT_INDEX")` is `SchemaError::Python("ValueError")`
/// here (the kind only; the call site names the index check). `list` (a list bucket) and
/// `mapping` (a plain dict) are type-enforced: `CompiledEntryIndex` is `IndexMap<K, Vec<_>>`;
/// `extra` appends an equal-looking copy of a member (Python: a bare `object()`, which the
/// `Arc<CompiledDemandEntry>` bucket cannot hold).
#[test]
fn test_damaged_requirement_indexes_report_the_index_category() {
    use pietto_plan::_project::project_sql_plan_requirements::CompiledDemandEntry;
    let built = ordinary();
    let root = load(&built);
    let (artifact, _) = emit_compiled(&root, &values(&root), None, &ExecArtifactPortImpl)
        .unwrap_or_else(|_| panic!("emit_compiled"));
    let request = &artifact.request;
    let report = request.report.clone().expect("a report");
    let verification = &request.verification;
    let port = pietto_emit::ports::CompletionPortImpl;
    let verify = |report: &Arc<CompiledRequirementReport>| {
        category(verify_compiled_requirement_report(
            &port,
            report,
            verification,
        ))
    };
    assert_eq!(verify(&report), "accepted");
    let copy = |r: &CompiledRequirementReport| CompiledRequirementReport {
        verification: r.verification.clone(),
        plan: r.plan.clone(),
        entries: r.entries.clone(),
        links: r.links.clone(),
        by_family: r.by_family.clone(),
        by_subject: r.by_subject.clone(),
        by_definition: r.by_definition.clone(),
        by_stage: r.by_stage.clone(),
        by_input_use: r.by_input_use.clone(),
        proved: r.proved.clone(),
        enforcement_required: r.enforcement_required.clone(),
    };
    /// Every damage of one index (`damages(index)`): the largest bucket changed, or the key order.
    type Index<K> = indexmap::IndexMap<K, Vec<Arc<CompiledDemandEntry>>>;
    fn damages<K: Clone + std::hash::Hash + Eq>(
        index: &Index<K>,
        entries: &[Arc<CompiledDemandEntry>],
    ) -> Vec<(&'static str, Index<K>)> {
        let (key, bucket) = (index.iter())
            .rev()
            .max_by_key(|(_, bucket)| bucket.len())
            .map(|(k, b)| (k.clone(), b.clone()))
            .expect("a bucket");
        let with = |value: Vec<Arc<CompiledDemandEntry>>| {
            let mut changed = index.clone();
            changed.insert(key.clone(), value);
            changed
        };
        let first = &bucket[0];
        let twin = Arc::new(CompiledDemandEntry {
            position: first.position,
            r#ref: first.r#ref.clone(),
            family: first.family,
            subkind: first.subkind.clone(),
            subject: first.subject.clone(),
            scope: first.scope.clone(),
            origin: first.origin.clone(),
            role: first.role.clone(),
        });
        let mut out = vec![
            ("missing", with(bucket[..bucket.len() - 1].to_vec())),
            ("extra", with([&bucket[..], &[twin]].concat())),
            (
                "duplicate",
                with([&bucket[..], std::slice::from_ref(first)].concat()),
            ),
        ];
        if bucket.len() >= 2 {
            out.push(("reordered", with(bucket.iter().rev().cloned().collect())));
        }
        let outsider = entries
            .iter()
            .find(|e| bucket.iter().all(|b| !Arc::ptr_eq(e, b)));
        if let Some(outsider) = outsider {
            out.push((
                "foreign",
                with([std::slice::from_ref(outsider), &bucket[1..]].concat()),
            ));
        }
        if index.len() >= 2 {
            out.push((
                "key_order",
                index
                    .iter()
                    .rev()
                    .map(|(k, b)| (k.clone(), b.clone()))
                    .collect(),
            ));
        }
        out
    }
    let mut kinds = std::collections::BTreeSet::new();
    let mut refuse = |name: &str, forged: CompiledRequirementReport, kind: &'static str| {
        kinds.insert(kind);
        assert_eq!(verify(&Arc::new(forged)), "ValueError", "{name} {kind}");
    };
    for (kind, index) in damages(&report.by_family, &report.entries) {
        refuse(
            "by_family",
            CompiledRequirementReport {
                by_family: index,
                ..copy(&report)
            },
            kind,
        );
    }
    for (kind, index) in damages(&report.by_subject, &report.entries) {
        refuse(
            "by_subject",
            CompiledRequirementReport {
                by_subject: index,
                ..copy(&report)
            },
            kind,
        );
    }
    for (kind, index) in damages(&report.by_definition, &report.entries) {
        refuse(
            "by_definition",
            CompiledRequirementReport {
                by_definition: index,
                ..copy(&report)
            },
            kind,
        );
    }
    for (kind, index) in damages(&report.by_stage, &report.entries) {
        refuse(
            "by_stage",
            CompiledRequirementReport {
                by_stage: index,
                ..copy(&report)
            },
            kind,
        );
    }
    for (kind, index) in damages(&report.by_input_use, &report.entries) {
        refuse(
            "by_input_use",
            CompiledRequirementReport {
                by_input_use: index,
                ..copy(&report)
            },
            kind,
        );
    }
    let expected = [
        "duplicate",
        "extra",
        "foreign",
        "key_order",
        "missing",
        "reordered",
    ];
    assert_eq!(kinds.into_iter().collect::<Vec<_>>(), expected);
    // An unchanged copy verifies: the refusals come from the damaged indexes.
    assert_eq!(verify(&Arc::new(copy(&report))), "accepted");
}

/// tests/test_project_verification_scope.py::test_unknown_origin_role_or_provenance_is_refused
#[test]
fn test_unknown_origin_role_or_provenance_is_refused() {
    let built = ordinary();
    let root = load(&built);
    let records: Records = (root.description.records())
        .map(|r| (r.address.clone(), r.clone()))
        .collect();
    assert_eq!(
        category(verify_compiled_requirement_inputs(&records)),
        "accepted"
    );
    let origins: Vec<_> = (records.values())
        .filter(|r| r.address.kind == "requirement_origin")
        .collect();
    let names = fields_of("requirement_origin").expect("fields");
    for origin in [origins[0], origins[origins.len() - 1]] {
        for field in ["role", "provenance"] {
            let mut values = origin.values.clone();
            let at = names.iter().position(|name| *name == field).expect("field");
            values[at] = Value::Str("unknown".to_owned());
            let mut damaged = records.clone();
            damaged.insert(
                Arc::new(origin.address.clone()),
                Arc::new(
                    pietto_project_base::_project::project_compiled_schema::Record {
                        address: origin.address.clone(),
                        values,
                    },
                ),
            );
            assert_eq!(
                category(verify_compiled_requirement_inputs(&damaged)),
                "COMPILED_REQUIREMENT_ORIGIN_KIND",
                "{field}"
            );
        }
    }
}

/// tests/test_project_verification_scope.py::test_change_between_calls_reports_the_exact_first_failure
///
/// The root's `description` is an `Arc<Description>` without interior mutability, so the change
/// between calls is a root whose description differs (Python swaps `description.members` in
/// place). `content`: Python's bare `object()` value (`COMPILED_VALUE` from the description check)
/// is type-enforced by `Value`; a changed valid value (the first record's last value) is
/// refused by the description check, which runs again on the changed root and reports its
/// first failure for that record (`COMPILED_SOURCE_FAMILY`); the unchanged root verifies before
/// and after.
/// `record_identity` (an equal copy of the record) is type-enforced: records are compared by
/// value (`model.rs` shortcut note).
#[test]
fn test_change_between_calls_reports_the_exact_first_failure() {
    let built = ordinary();
    let root = load(&built);
    root.verify().unwrap_or_else(|_| panic!("verifies"));
    let description = &root.description;
    let group = (description.members.iter())
        .position(|(_, records)| !records.is_empty())
        .expect("a group");
    let mut members = description.members.clone();
    let victim = Arc::make_mut(&mut members[group].1[0]);
    let last = victim.values.len() - 1;
    victim.values[last] = match &victim.values[last] {
        Value::Int(i) => Value::Int(i + 1),
        _ => Value::Int(-1),
    };
    let changed = Arc::new(CompiledProjectInput {
        proven: Default::default(),
        description: Arc::new(
            pietto_project_base::_project::project_compiled_schema::Description {
                compatibility: description.compatibility.clone(),
                query: description.query.clone(),
                members,
            },
        ),
        bundle: root.bundle.clone(),
        changed: Default::default(),
        texts: Default::default(),
        check: root.check.clone(),
        records: root.records.clone(),
    });
    assert_eq!(category(changed.verify()), "COMPILED_SOURCE_FAMILY");
    root.verify().unwrap_or_else(|_| panic!("verifies again"));
}

/// tests/test_project_verification_scope.py::test_a_changed_plan_input_never_hits
///
/// The verdicts of one top-level call over the base input and each one-field change, twice, and
/// the runs of the plan check (Python's `[1, 1, 2, 2, 2, 2, 2]` per argument key): read from
/// `project_verification_scope::audit`'s calls in order (a hit is a call that did not run).
/// The in-place `plan.bindings` change between calls is type-enforced: `Arc<ProjectSQLPlan>`
/// without interior mutability.
#[test]
fn test_a_changed_plan_input_never_hits() {
    use pietto_emit::_project::project_sql_emission_cli::_prepare_emission_context;
    use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy as Policy;
    use pietto_plan::_project::project_sql_plan_verification::{
        ProjectSQLPlanVerificationIssue as Issue, verify_project_sql_plan,
    };
    use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
    use pietto_project_base::_project::project_verification_scope::entry;
    use pietto_project_core::_project::module_catalog::occ_def_name;
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fp_plan2/named_chain");
    let files: Vec<(String, String)> = ["main.pietto", "contract.json"]
        .iter()
        .map(|name| {
            let text = std::fs::read_to_string(dir.join(name)).expect("fixture");
            ((*name).to_owned(), text)
        })
        .collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    let prepared = || {
        let root = crate::forge::project(&files);
        _prepare_emission_context(&root, &"contract.json".into())
            .unwrap_or_else(|_| panic!("emission context"))
    };
    let (first, second) = (prepared(), prepared());
    let owner = |name: &str| {
        (first.owners.iter())
            .find(|o| occ_def_name(&first.ast, &o.definition) == Some(name))
            .expect("owner")
            .clone()
    };
    let (result, other) = (owner("result"), owner("second"));
    let build = || {
        let built = build_project_sql_plan(
            &first.ast,
            &first.completed,
            &first.bundle,
            &result,
            Policy::PreserveLiterals,
        )
        .unwrap_or_else(|_| panic!("plan"));
        let Plan::ProjectSQLPlan(plan) = built else {
            panic!("a plan")
        };
        plan
    };
    let (plan, twin) = (build(), build());
    type Args = (
        Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlan>,
        Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
        Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
        Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
        Policy,
        Arc<pietto_plan::_project::project_sql_plan_literals::ProjectSQLFixedEnvelope>,
    );
    let base: Args = (
        plan.clone(),
        first.completed.clone(),
        first.bundle.clone(),
        result.clone(),
        Policy::PreserveLiterals,
        plan.fixed_envelope.clone(),
    );
    let changed: Vec<Args> = vec![
        (
            twin.clone(),
            base.1.clone(),
            base.2.clone(),
            base.3.clone(),
            base.4,
            twin.fixed_envelope.clone(),
        ),
        (
            base.0.clone(),
            second.completed.clone(),
            base.2.clone(),
            base.3.clone(),
            base.4,
            base.5.clone(),
        ),
        (
            base.0.clone(),
            base.1.clone(),
            second.bundle.clone(),
            base.3.clone(),
            base.4,
            base.5.clone(),
        ),
        (
            base.0.clone(),
            base.1.clone(),
            base.2.clone(),
            other.clone(),
            base.4,
            base.5.clone(),
        ),
        (
            base.0.clone(),
            base.1.clone(),
            base.2.clone(),
            base.3.clone(),
            Policy::BindSafeLiterals,
            base.5.clone(),
        ),
        (
            base.0.clone(),
            base.1.clone(),
            base.2.clone(),
            base.3.clone(),
            base.4,
            twin.fixed_envelope.clone(),
        ),
    ];
    let verdict = |(p, c, b, o, policy, envelope): &Args| {
        verify_project_sql_plan(
            &first.ast,
            &Plan::ProjectSQLPlan(p.clone()),
            c,
            b,
            o,
            *policy,
            Some(envelope),
        )
        .unwrap_or_else(|_| panic!("verification result"))
        .issues
        .clone()
    };
    let (issues, audit) =
        pietto_project_base::_project::project_verification_scope::audit::audited(|| {
            entry(|| {
                let mut calls = vec![base.clone(), base.clone()];
                calls.extend(changed.iter().cloned());
                calls.extend(changed.iter().cloned());
                calls.iter().map(verdict).collect::<Vec<_>>()
            })
        });
    let hits: Vec<bool> = (audit.calls.iter())
        .filter(|(check, _)| *check == "project_sql_plan_verification._verify_project_sql_plan")
        .map(|(_, hit)| *hit)
        .collect();
    // Each passing input runs once, each failing one on every call: base, base, the six
    // changes, then the six again (the passing twin hits).
    let mut runs = vec![false, true];
    runs.extend([false; 6]);
    runs.push(true);
    runs.extend([false; 5]);
    assert_eq!(hits, runs);
    assert!(audit.divergences.is_empty(), "{audit:?}");
    let failures = [
        Issue::RootContinuity,
        Issue::RootContinuity,
        Issue::RootContinuity,
        Issue::LiteralTransport,
        Issue::LiteralTransport,
    ];
    let mut expected: Vec<Vec<Issue>> = vec![vec![], vec![]];
    for _ in 0..2 {
        expected.push(vec![]);
        expected.extend(failures.iter().map(|f| vec![*f]));
    }
    assert_eq!(issues, expected);
    assert_eq!(verdict(&base), Vec::<Issue>::new());
}

// The budget routes (`_route`, `_guarded_route`, `ROUTES`): one public call each; everything it
// consumes is built before, outside the call.

const GUARDED_ROUTES: [&str; 7] = [
    "guarded",
    "guarded_template",
    "refinement",
    "program",
    "statement",
    "render",
    "native_guard",
];

const ROUTES: [&str; 19] = [
    "prepare",
    "bind",
    "lower",
    "inspect",
    "execution",
    "describe",
    "live",
    "public_attempt",
    "public_mysql_attempt",
    "public_adbc_attempt",
    "guarded",
    "guarded_template",
    "refinement",
    "program",
    "statement",
    "render",
    "native_guard",
    "emit_sql",
    "emit_sql_all",
];

/// A route's public call; it returns the lowered SQL for `lower` (else the emission's stdout, or
/// nothing).
type Call = Box<dyn Fn() -> Vec<u8>>;

type Template = Arc<pietto_exec::_project::project_execution_template::ExecutionTemplate>;

/// `_world`'s fixtures (Python: module scope), built once per test.
struct Worlds {
    /// `ordinary` and `mysql_ordinary`: the rows probe template and its compiled build.
    ordinary: (Template, Built),
    mysql: (Template, Built),
    /// `guarded`: the refined `refined_tied_subject` case, compiled with its preparation.
    guarded: Built,
    /// `emission`: the named chain per target (postgres, mysql).
    emission: [std::path::PathBuf; 2],
}

/// `variant` names the guarded case's own project directory (the tests run in parallel).
fn worlds(variant: &str) -> Worlds {
    use pietto_exec::_project::project_guard_preparation::prepare_guarded_output;
    use pietto_exec::_project::project_refinement::{TieRefinement, prepare_refinement};
    let world = |original: Template| {
        let built = compiled(&original.artifact, None, None);
        (original, built)
    };
    let original = crate::guard_fixture::edited(
        70,
        "refined_tied_subject",
        "postgres",
        variant,
        str::to_owned,
    );
    let output = prepare_guarded_output(&original, None)
        .unwrap_or_else(|_| panic!("prepare_guarded_output"));
    let refinement = prepare_refinement(
        &original.artifact,
        &crate::forge::capabilities(&original.artifact, 1),
        &Arc::new(TieRefinement::default()),
        Some(output),
        None,
    )
    .unwrap_or_else(|_| panic!("prepare_refinement"));
    let fixtures = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fp_plan2");
    let emission = |name: &str| {
        let files: Vec<(&str, String)> = ["main.pietto", "contract.json"]
            .into_iter()
            .map(|file| {
                let text = std::fs::read_to_string(fixtures.join(name).join(file));
                (file, text.expect("fixture"))
            })
            .collect();
        let files: Vec<(&str, &str)> = files.iter().map(|(f, t)| (*f, t.as_str())).collect();
        crate::forge::project(&files)
    };
    Worlds {
        ordinary: world(crate::forge::template()),
        mysql: world(crate::forge::template_with(None, "mysql", None, None)),
        guarded: compiled(&original.artifact, Some(&original), Some(&refinement)),
        emission: [emission("named_chain"), emission("named_chain_mysql")],
    }
}

/// `_route(name, world)[0]` (and `_guarded_route`): each route loads its own fresh root.
fn route(name: &'static str, worlds: &Worlds) -> Call {
    use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql;
    use pietto_exec::_project::project_execution::{
        ExecutionLimits, MySQLAccess, prepare_compiled_execution,
    };
    use pietto_exec::_project::project_execution_template::{
        bind_values, describe_compiled_binding, prepare_compiled_template, prepare_live_template,
    };
    use pietto_exec::_project::project_public_execution::{
        prepare_attempt, prepare_mysql_attempt, prepare_postgres_adbc_attempt,
    };
    use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
    if name.starts_with("emit_sql") {
        // `compile_sql` / `compile_all_sql`: each call reads the project afresh.
        let (root, options): (_, &[&str]) = if name == "emit_sql" {
            const OPTIONS: [&str; 4] = [
                "--module=main.pietto",
                "--kind=table",
                "--name=result",
                "--dialect=postgres",
            ];
            (&worlds.emission[0], &OPTIONS)
        } else {
            (&worlds.emission[1], &["--all", "--dialect=mysql"])
        };
        let mut arguments = vec![PyStr::from(
            format!("--project={}", root.display()).as_str(),
        )];
        arguments.extend(options.iter().map(|option| PyStr::from(*option)));
        for option in [
            "--emission-contract=contract.json",
            "--literal-policy=preserve",
            "--format=json",
        ] {
            arguments.push(PyStr::from(option));
        }
        return Box::new(move || {
            let result = run_project_emit_sql(&arguments).unwrap_or_else(|_| panic!("{name}"));
            assert_eq!(result.exit_code, 0, "{name}: {:?}", result.stderr);
            result.stdout.clone()
        });
    }
    let supported = crate::forge::supported();
    let (original, built) = match name {
        "public_mysql_attempt" => (Some(&worlds.mysql.0), &worlds.mysql.1),
        _ if GUARDED_ROUTES.contains(&name) => (None, &worlds.guarded),
        _ => (Some(&worlds.ordinary.0), &worlds.ordinary.1),
    };
    let root = load(built);
    let values = values(&root);
    if GUARDED_ROUTES.contains(&name) {
        return guarded_route(name, &root, &values);
    }
    let loaded = prepare_compiled_template(&root, &supported)
        .unwrap_or_else(|_| panic!("prepare_compiled_template"));
    let twos = |template: &Template| {
        let pairs: Vec<_> = (template.slots.iter())
            .map(|slot| (slot.clone(), crate::forge::int(2)))
            .collect();
        bind_values(template, &pairs, None).unwrap_or_else(|_| panic!("bind_values"))
    };
    let access = Arc::new(crate::forge::pg("phase66", "unused-fixture"));
    let limits = Arc::new(ExecutionLimits::default());
    let schemas = || vec!["public".to_owned(), "pg_catalog".to_owned()];
    match name {
        "prepare" => Box::new(move || {
            prepare_compiled_template(&root, &supported).unwrap_or_else(|_| panic!("prepare"));
            Vec::new()
        }),
        "bind" => Box::new(move || {
            twos(&loaded);
            Vec::new()
        }),
        "lower" => Box::new(move || {
            let (artifact, _) = emit_compiled(&root, &values, None, &ExecArtifactPortImpl)
                .unwrap_or_else(|_| panic!("lower"));
            artifact.rendered.sql.to_vec()
        }),
        "inspect" => {
            use pietto_emit::_project::project_sql_emission_inspection::{
                InspectionArtifact as Inspected, InspectionRequest as Requested,
                inspect_project_sql_emission,
            };
            let (artifact, _) = emit_compiled(&root, &values, None, &ExecArtifactPortImpl)
                .unwrap_or_else(|_| panic!("emit_compiled"));
            Box::new(move || {
                inspect_project_sql_emission(
                    &Inspected::Compiled(artifact.clone()),
                    &Requested::Compiled(artifact.request.clone()),
                    &pietto_compiled::ports::CompiledEmissionCheckImpl,
                )
                .unwrap_or_else(|message| panic!("inspect: {message}"));
                Vec::new()
            })
        }
        "describe" => {
            let binding = twos(&loaded);
            Box::new(move || {
                describe_compiled_binding(&binding, "postgres_rows")
                    .unwrap_or_else(|_| panic!("describe"));
                Vec::new()
            })
        }
        "live" => {
            let original = original.expect("a live template").clone();
            Box::new(move || {
                prepare_live_template(&original.artifact, None, None, &supported)
                    .unwrap_or_else(|_| panic!("live"));
                Vec::new()
            })
        }
        "public_attempt" => Box::new(move || {
            prepare_attempt(
                &loaded,
                access.clone(),
                "postgres_rows",
                schemas(),
                pietto_exec::_project::project_execution::Verify::Trust,
                limits.clone(),
                "stable",
                None,
                None,
                &supported,
            )
            .unwrap_or_else(|_| panic!("public_attempt"));
            Vec::new()
        }),
        "public_mysql_attempt" => {
            let access = Arc::new(MySQLAccess {
                host: "127.0.0.1".to_owned(),
                port: 3306,
                database: "phase66".to_owned(),
                user: "pietto_query".to_owned(),
                password: "unused".to_owned(),
                ca_file: "/ca.pem".to_owned(),
                account: "pietto_query".to_owned(),
                roles: "NONE".to_owned(),
                verify_identity: true,
                loopback_tls_exception: false,
                transaction_observation: "performance_schema_own_transaction".to_owned(),
            });
            Box::new(move || {
                prepare_mysql_attempt(
                    &loaded,
                    access.clone(),
                    vec!["phase66".to_owned()],
                    pietto_exec::_project::project_execution::Verify::Trust,
                    limits.clone(),
                    "stable",
                    None,
                    None,
                    &supported,
                )
                .unwrap_or_else(|_| panic!("public_mysql_attempt"));
                Vec::new()
            })
        }
        // Python first removes ambient `PG*` variables (a Windows runner sets some): the
        // prepared attempt refuses them, so the tests reaching it start with `rerun_clean`.
        "public_adbc_attempt" => Box::new(move || {
            prepare_postgres_adbc_attempt(
                &loaded,
                access.clone(),
                schemas(),
                pietto_exec::_project::project_execution::Verify::Trust,
                limits.clone(),
                "stable",
                None,
                None,
                &supported,
            )
            .unwrap_or_else(|_| panic!("public_adbc_attempt"));
            Vec::new()
        }),
        "execution" => {
            let binding = twos(&loaded);
            let premise = Arc::new(crate::forge::pg_premise(
                &access,
                &binding.artifact,
                &["public", "pg_catalog"],
                "postgres_rows",
            ));
            Box::new(move || {
                prepare_compiled_execution(
                    &binding,
                    Access::PostgresAccess(access.clone()),
                    "postgres_rows",
                    limits.clone(),
                    "stable",
                    Some(premise.clone()),
                    None,
                    None,
                    false,
                    &supported,
                )
                .unwrap_or_else(|_| panic!("execution"));
                Vec::new()
            })
        }
        other => panic!("{other}"),
    }
}

/// `_guarded_route(name, root, values)`: one public call of the compiled guarded and refined
/// chain.
fn guarded_route(name: &'static str, root: &Arc<CompiledProjectInput>, values: &[PyValue]) -> Call {
    use pietto_exec::_project::project_execution_template::bind_values;
    use pietto_exec::_project::project_guard_preparation::{
        CompiledGuardedArtifact, CompiledPendingGuardScope, prepare_compiled_guarded,
        prepare_guarded_template,
    };
    use pietto_exec::_project::project_guard_program::{prepare_program, statement_for};
    use pietto_exec::_project::project_guard_rendering::render_guard;
    use pietto_exec::_project::project_guard_verification::verify_native_guard;
    use pietto_exec::_project::project_refinement::prepare_compiled_refinement;
    use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
    // `emit_compiled`'s guarded artifact, as `prepare_compiled_template` wraps it.
    let (base, scope) = emit_compiled(root, values, None, &ExecArtifactPortImpl)
        .unwrap_or_else(|_| panic!("emit_compiled"));
    let (obligations, enforcement) = scope.expect("a guarded root");
    let guard_scope = Arc::new(CompiledPendingGuardScope {
        request: base.request.clone(),
        obligations,
        enforcement,
    });
    let artifact =
        Artifact::CompiledGuardedArtifact(Arc::new(CompiledGuardedArtifact { base, guard_scope }));
    let candidate = prepare_compiled_guarded(&artifact).unwrap_or_else(|_| panic!("guarded"));
    if name == "guarded" {
        return Box::new(move || {
            prepare_compiled_guarded(&artifact).unwrap_or_else(|_| panic!("guarded"));
            Vec::new()
        });
    }
    if name == "guarded_template" {
        return Box::new(move || {
            prepare_guarded_template(&candidate).unwrap_or_else(|_| panic!("template"));
            Vec::new()
        });
    }
    let template = prepare_guarded_template(&candidate).unwrap_or_else(|_| panic!("template"));
    let pairs: Vec<_> = (template.slots.iter().cloned())
        .zip(values.iter().cloned())
        .collect();
    assert_eq!(pairs.len(), template.slots.len(), "zip(strict=True)");
    let rebound = bind_values(&template, &pairs, None).unwrap_or_else(|_| panic!("bind_values"));
    let guarded = rebound.guarded.clone().expect("a guarded binding");
    let refine = {
        let (rebound, guarded) = (rebound.clone(), guarded.clone());
        move || {
            prepare_compiled_refinement(&rebound.artifact, Some(rebound.clone()), Some(&guarded))
                .unwrap_or_else(|_| panic!("refinement"))
        }
    };
    if name == "refinement" {
        return Box::new(move || {
            refine();
            Vec::new()
        });
    }
    let refined = refine();
    let program = {
        let rebound = rebound.clone();
        move || {
            prepare_program(&guarded, Some(rebound.clone()), Some(refined.clone()))
                .unwrap_or_else(|_| panic!("program"))
        }
    };
    if name == "program" {
        return Box::new(move || {
            program();
            Vec::new()
        });
    }
    let program = program();
    if name == "statement" {
        return Box::new(move || {
            statement_for(&program, "guard", None).unwrap_or_else(|_| panic!("statement"));
            Vec::new()
        });
    }
    let statement = statement_for(&program, "guard", None).unwrap_or_else(|_| panic!("statement"));
    if name == "render" {
        return Box::new(move || {
            render_guard(&statement).unwrap_or_else(|_| panic!("render"));
            Vec::new()
        });
    }
    let native = render_guard(&statement).unwrap_or_else(|_| panic!("render"));
    assert_eq!(name, "native_guard");
    Box::new(move || {
        verify_native_guard(&native).unwrap_or_else(|_| panic!("native_guard"));
        Vec::new()
    })
}

/// tests/test_project_verification_scope.py::test_memo_hits_never_hide_a_failure
///
/// Inject (Q2 (b) extended): Python's `_ShadowScope` (every hit re-runs the complete check it
/// skips) is `project_verification_scope::audit` (feature `forge-counters`, this crate's
/// dev-dependency on pietto-project-base). Every route hits a mark and no re-run fails; `lower`
/// renders the same SQL with and without the audit (its `CompiledEmissionArtifact` type is
/// type-enforced).
#[test]
fn test_memo_hits_never_hide_a_failure() {
    if crate::forge::rerun_clean() {
        return;
    }
    use pietto_project_base::_project::project_verification_scope::audit::audited;
    let worlds = worlds("-scope-memo");
    for name in ROUTES {
        let call = route(name, &worlds);
        let expected = call();
        let (observed, audit) = audited(&call);
        assert!(
            !audit.hits().is_empty() && audit.divergences.is_empty(),
            "{name}: {audit:?}"
        );
        if name == "lower" {
            assert_eq!(observed, expected);
        }
    }
}

/// `DECORATED`'s `entry` rows outside `OWNER_ONLY` (`result_schema`, `verify_native`): module and
/// function.
const ENTRIES: [(&str, &str); 29] = [
    ("project_compiled_lowering", "emit_compiled"),
    ("project_execution", "compiled_output"),
    ("project_execution", "prepare_compiled_execution"),
    ("project_execution_binding_verification", "verify_binding"),
    ("project_execution_binding_verification", "verify_template"),
    ("project_execution_template", "bind_values"),
    ("project_execution_template", "describe_compiled_binding"),
    ("project_execution_template", "prepare_compiled_template"),
    ("project_execution_template", "prepare_live_template"),
    ("project_guard_preparation", "prepare_compiled_guarded"),
    ("project_guard_preparation", "prepare_guarded_output"),
    ("project_guard_preparation", "prepare_guarded_template"),
    ("project_guard_program", "prepare_program"),
    ("project_guard_program", "statement_for"),
    ("project_guard_rendering", "render_guard"),
    ("project_guard_verification", "verify_native_guard"),
    ("project_guard_verification", "verify_program"),
    ("project_guard_verification", "verify_statement"),
    ("project_public_execution", "prepare_attempt"),
    ("project_public_execution", "prepare_mysql_attempt"),
    ("project_public_execution", "prepare_postgres_adbc_attempt"),
    ("project_refinement", "prepare_compiled_refinement"),
    ("project_refinement_verification", "verify_refinement"),
    ("project_result_output", "prepare_output"),
    ("project_result_output", "verify_output"),
    ("project_sql_emission_cli", "_emit_batch_owner"),
    ("project_sql_emission_cli", "emit_batch"),
    ("project_sql_emission_cli", "_run_project_emit_sql_single"),
    (
        "project_sql_emission_inspection",
        "inspect_project_sql_emission",
    ),
];

/// `MEMOIZED`: the memoized checks, the analysis bundle's (X1), and those whose mark the checked
/// value itself carries: a plan's, an execution request's, a prepared emission's, its reports', its
/// artifact's, an output's and an Arrow result's.
const MEMOIZED: [&str; 22] = [
    "model._verify_compiled_input",
    "project_query_block_ir_verification._verify_compiled_query_block_ir",
    "project_sql_plan_verification._verify_compiled_sql_plan",
    "project_compiled_verification._verify_compiled_emission",
    "project_sql_plan_requirements._verify_compiled_requirement_report",
    "project_guard_preparation._verify_scope",
    "project_guard_preparation._verify_preparation",
    "project_sql_plan_verification._verify_project_sql_plan",
    pietto_plan::_project::project_sql_plan::ANALYSIS_BUNDLE_CHECK,
    "project_execution._verify_execution_structure",
    "project_guard_runtime.verify_guarded_execution",
    "project_refinement_enumeration.verify_refined_execution",
    "project_sql_plan_requirements._verify_report",
    "project_sql_plan_source_maps._verify_map",
    "project_sql_plan_target_assessment._verify",
    "project_sql_emission_verification.prepared_current",
    "project_sql_emission_verification._verify_base_structure",
    "project_duckdb_emission.verify_artifact",
    "project_sqlite_emission.verify_artifact",
    "project_result_output._verify_output",
    "project_result_binding.verify_producer_binding",
    "project_arrow_result.verify_arrow_binding",
];

/// An `entry` closure's type name without generic arguments and closure segments:
/// `(module, function)` of its enclosing function.
fn enclosing(closure: &str) -> (String, String) {
    let mut depth = 0usize;
    let plain: String = (closure.chars())
        .filter(|c| {
            match c {
                '<' => depth += 1,
                '>' => depth -= 1,
                _ => return depth == 0,
            }
            false
        })
        .collect();
    let mut parts = (plain.rsplit("::")).filter(|part| *part != "{{closure}}");
    let function = parts.next().unwrap_or_default().to_owned();
    (parts.next().unwrap_or_default().to_owned(), function)
}

/// tests/test_project_verification_scope.py::test_every_scope_entry_is_reached_by_a_route
///
/// One audited pass over the routes (each built before the audit starts): every declared entry
/// runs, as the route's public call or nested in it (`audit.entries`: each `entry` call's
/// closure type names its enclosing function). Every `once` call names a memoized check, and every
/// `shared` call names membership's walk or the opened emission contract's JSON parse. Type-
/// enforced: that no mark holds a job-layer object and that each memoized check refuses a foreign
/// `object()` (`once` is reached only through typed call sites; a failed check records
/// no mark: the scope module's `failed_check_records_no_mark`).
#[test]
fn test_every_scope_entry_is_reached_by_a_route() {
    if crate::forge::rerun_clean() {
        return;
    }
    use pietto_project_base::_project::project_verification_scope::audit::audited;
    let worlds = worlds("-scope-entries");
    let calls: Vec<Call> = ROUTES.iter().map(|name| route(name, &worlds)).collect();
    let ((), audit) = audited(|| {
        for call in &calls {
            call();
        }
    });
    let reached: std::collections::BTreeSet<_> = audit
        .entries
        .iter()
        .map(|closure| enclosing(closure))
        .collect();
    let missing: Vec<_> = (ENTRIES.iter())
        .filter(|(module, function)| {
            !reached.contains(&((*module).to_owned(), (*function).to_owned()))
        })
        .collect();
    assert_eq!(missing, Vec::<&(&str, &str)>::new(), "reached: {reached:?}");
    assert!(!audit.calls.is_empty());
    for (check, _) in &audit.calls {
        assert!(MEMOIZED.contains(check), "{check}");
    }
    let shared: std::collections::BTreeSet<_> =
        audit.shared.iter().map(|&(check, _)| check).collect();
    assert_eq!(
        shared,
        std::collections::BTreeSet::from([
            pietto_plan::_project::project_sql_plan_source_maps::MEMBERSHIP,
            pietto_emit::_project::project_sql_emission_contract::CONTRACT_JSON,
        ])
    );
}
