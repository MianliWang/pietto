//! `tests/test_project_r2_proposal.py`: R2 over a forged unopenable workspace
//! (`object.__new__(WorkspaceRef)` at `/not-opened`), its last checks, and the live preparation's
//! own refusals. Every node replays its recorded calls (`common::replay`), then asserts its test's
//! own expectations.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::serialize_emission;
use pietto_emit::_project::project_sql_emission_paired::closed;
use pietto_exec::_project::project_execution_template::bind_values;
use pietto_exec::_project::project_public_execution::emit_live;
use pietto_exec::_project::project_public_r2_proposal::{
    R2SourceInput, prepare_live_refinement, retained_requirements,
};
use pietto_exec::_project::project_refinement::{_compiled_now, RefinedQuery};
use pietto_exec::_project::project_refinement_rendering::render;
use pietto_exec::_project::project_refinement_verification::{page_syntax, verify_native};
use pietto_execution::execution::_query::{CompiledQuery, Template, export_bundle, load_bundle};
use pietto_execution::py::{Instance, Value};

use super::common::*;

fn calls<'a>(outcomes: &'a [(String, Outcome)], kind: &str) -> Vec<&'a Outcome> {
    outcomes
        .iter()
        .filter(|(k, _)| k == kind)
        .map(|(_, o)| o)
        .collect()
}

fn r2(outcomes: &[(String, Outcome)]) -> Vec<Outcome> {
    (outcomes.iter())
        .filter(|(k, _)| k != "prepare")
        .map(|(_, o)| o.clone())
        .collect()
}

fn value_error(detail: &str) -> Outcome {
    ("raised:ValueError".to_owned(), Some(detail.to_owned()))
}

fn ok_prepared() -> Outcome {
    ("ok:LiveR2Preparation".to_owned(), None)
}

fn native_sql() -> Outcome {
    r1004("REFINEMENT_NATIVE_SQL")
}

/// tests/test_project_r2_proposal.py::test_r2_reads_now_on_postgres
#[test]
fn test_r2_reads_now_on_postgres() {
    const NOW_FORMS: &[(&str, Option<&str>)] = &[
        ("seen", None),
        ("seen_beside_source", None),
        ("where", None),
        ("comparison_item", None),
        ("or", None),
        ("date_of", Some("PUBLIC_R2_STATEMENT_SNAPSHOT")),
        ("coalesce", Some("PUBLIC_R2_STATEMENT_SNAPSHOT")),
        ("lower_beside", Some("PUBLIC_R2_STATEMENT_SNAPSHOT")),
        ("conditional_sum", Some("PUBLIC_R2_STATEMENT_SNAPSHOT")),
        ("lower_alone", Some("REFINEMENT_NATIVE_SQL")),
        ("computed_key", Some("PUBLIC_R2_COMPUTED_GROUP_KEY")),
        ("computed_output", Some("MEANING_OUTPUT")),
    ];
    let nodes = replay("test_r2_reads_now_on_postgres");
    assert_eq!(nodes.len(), NOW_FORMS.len());
    for (node, outcomes, _) in &nodes {
        let (_, detail) = *NOW_FORMS
            .iter()
            .find(|(f, _)| *f == param(node))
            .expect("form");
        let prepared = calls(outcomes, "prepare");
        if detail == Some("MEANING_OUTPUT") {
            assert!(prepared.is_empty(), "{node}");
        } else {
            let want = detail.map_or_else(ok_prepared, value_error);
            assert_eq!(prepared, [&want], "{node}");
        }
        let refusals = r2(outcomes);
        assert_eq!(refusals.len(), 2, "{node}");
        for refusal in refusals {
            match detail {
                None => assert_eq!(refusal.0, "PIE-R1009", "{node}"),
                Some(detail) => assert_eq!(refusal, r1004(detail), "{node}"),
            }
        }
    }
}

/// tests/test_project_r2_proposal.py::test_r2_checks_now_sql_only_when_restated_values_bind
#[test]
fn test_r2_checks_now_sql_only_when_restated_values_bind() {
    let nodes = replay("test_r2_checks_now_sql_only_when_restated_values_bind");
    let [(_, outcomes, _)] = &nodes[..] else {
        panic!("one node")
    };
    assert_eq!(
        r2(outcomes),
        [r1004("PUBLIC_R2_STATEMENT_SNAPSHOT"), workspace()]
    );
}

/// tests/test_project_r2_proposal.py::test_r2_refuses_a_computed_group_key_before_any_workspace
///
/// Python also forbids `open_workspace`: the `/not-opened` reference refuses any call that
/// reaches it (PIE-R1009), and none here does.
#[test]
fn test_r2_refuses_a_computed_group_key_before_any_workspace() {
    let nodes = replay("test_r2_refuses_a_computed_group_key_before_any_workspace");
    let [(_, outcomes, _)] = &nodes[..] else {
        panic!("one node")
    };
    // computed, let_where, two_lets, joined: refused; field: prepared; computed_where: refused;
    // field_where: prepared. A refused one's save and recover follow its preparation.
    let refused = [true, true, true, true, false, true, false];
    let mut rest = outcomes.iter();
    for (index, refused) in refused.into_iter().enumerate() {
        let (kind, prepared) = rest.next().expect("a preparation");
        assert_eq!(kind, "prepare", "case {index}");
        if !refused {
            assert_eq!(*prepared, ok_prepared(), "case {index}");
            continue;
        }
        assert_eq!(
            *prepared,
            value_error("PUBLIC_R2_COMPUTED_GROUP_KEY"),
            "case {index}"
        );
        for _ in 0..2 {
            let (_, refusal) = rest.next().expect("an R2 call");
            assert_eq!(
                *refusal,
                r1004("PUBLIC_R2_COMPUTED_GROUP_KEY"),
                "case {index}"
            );
        }
    }
    assert!(rest.next().is_none());
}

/// tests/test_project_r2_proposal.py::test_mysql_r2_refuses_a_form_that_0111_refused
#[test]
fn test_mysql_r2_refuses_a_form_that_0111_refused() {
    let nodes = replay("test_mysql_r2_refuses_a_form_that_0111_refused");
    assert!(nodes.len() > 30, "{}", nodes.len());
    for (node, outcomes, replay) in &nodes {
        assert_eq!(replay.queries.len(), 1, "{node}");
        assert_eq!(
            replay.queries[0].as_ref().expect("query")._main_emits,
            Some(false),
            "{node}"
        );
        assert_eq!(r2(outcomes), vec![unqualified(); 4], "{node}");
    }
}

/// Exercise newly emittable projections with the same source declarations and
/// save/recover calls as the historical remainder case. Earlier R2 checks win.
#[test]
fn test_mysql_r2_keeps_extended_numeric_forms_unqualified() {
    use pyvalue::json::{Key, Value as Json};

    fn field<'a>(record: &'a mut Json, name: &str) -> &'a mut Json {
        let Json::Object(fields) = record else {
            panic!("expected object")
        };
        &mut fields
            .iter_mut()
            .find(|(key, _)| *key == Key::Str(pyvalue::PyStr::from(name)))
            .expect("recorded field")
            .1
    }

    let (_, records) = nodes("test_mysql_r2_refuses_a_form_that_0111_refused")
        .into_iter()
        .find(|(node, _)| param(node) == "S15")
        .expect("remainder case");
    let [compile, calls @ ..] = &records[..] else {
        panic!("missing project")
    };
    assert_eq!(calls.len(), 4);
    let files = get(compile, "files");
    let source = text(get(files, "main.pietto"));
    let (head, _) = source.split_once("    select:").expect("selection");
    let key = |name: &str| Key::Str(pyvalue::PyStr::from(name));
    let mut record = Json::Object(vec![
        (key("args"), get(compile, "args").clone()),
        (key("files"), files.clone()),
    ]);
    let mut compile_body = |policy: &str, body: &str| {
        *field(field(&mut record, "args"), "literal_policy") = Json::Str(policy.into());
        *field(field(&mut record, "files"), "main.pietto") =
            Json::Str(format!("{head}    {body}\n").as_str().into());
        let mut replay = Replay::new();
        let query = replay.compile(&record).expect("ordinary compilation");
        (replay, query)
    };
    for (selection, refusal) in [
        ("r = d + n", unqualified()),
        ("r = abs(n)", unqualified()),
        ("r = id % 2", unqualified()),
        ("r = sum(n + 0)", unqualified()),
        ("r = count_distinct(x)", unqualified()),
        ("distinct x", r1004("REFINEMENT_COMPARISON_DOMAIN")),
        (
            "r = min(x) window(order by id)",
            r1004("REFINEMENT_WINDOW_FUNCTION"),
        ),
    ] {
        let (replay, query) = compile_body("preserve", &format!("select {selection}"));
        assert_eq!(query._main_emits, Some(false), "{selection}");
        let query = Value::Object(Instance::CompiledQuery(query));
        for call in calls {
            assert_eq!(replay.call(call, Some(&query)), refusal, "{selection}");
        }
    }

    // Use each query's own fixed values. An unknown named parameter forces
    // recover through the same qualification check without a binding.
    let mut save = calls[0].clone();
    let mut recover = calls[1].clone();
    assert_eq!(text(get(&save, "kind")), "save");
    assert_eq!(text(get(&recover, "kind")), "recover");
    for call in [&mut save, &mut recover] {
        *field(field(call, "args"), "values") = Json::Null;
    }
    let mut unbound = recover.clone();
    *field(field(&mut unbound, "args"), "parameters") = Json::Object(vec![(
        key("dict"),
        Json::Array(vec![Json::Array(vec![
            Json::Str("extra".into()),
            Json::Str("unexpected".into()),
        ])]),
    )]);
    for policy in ["preserve", "bind-safe"] {
        for (body, qualified, fixed) in [
            (
                "where id >= -9223372036854775808\n    select id",
                false,
                None,
            ),
            ("select low = -9223372036854775808", false, None),
            (
                "where id >= -9223372036854775807\n    select id",
                true,
                Some(i64::MAX),
            ),
            ("where id >= -(-2)\n    select id", true, Some(2)),
            (
                "select id\n\ntable unused:\n    from nums\n    select low = -9223372036854775808",
                true,
                None,
            ),
        ] {
            let (mut replay, query) = compile_body(policy, body);
            assert_eq!(query._main_emits, Some(qualified), "{policy}: {body}");
            if qualified {
                replay.queries.push(Some(query.clone()));
                let fixed = fixed.filter(|_| policy == "bind-safe");
                let int = |n: i64| {
                    Json::Object(vec![(key("int"), Json::Str(n.to_string().as_str().into()))])
                };
                let values = fixed.into_iter().map(int).collect();
                let mut bound = save.clone();
                *field(field(&mut bound, "args"), "values") =
                    Json::Object(vec![(key("tuple"), Json::Array(values))]);
                let (stage, reason) = first_page_on_mysql(&refined(&replay, &bound));
                assert_eq!((stage.as_str(), reason), ("read", None), "{policy}: {body}");
            }
            let query = Value::Object(Instance::CompiledQuery(query));
            let expected = if qualified {
                workspace()
            } else {
                unqualified()
            };
            for call in [&save, &recover, &unbound] {
                assert_eq!(
                    replay.call(call, Some(&query)),
                    expected,
                    "{policy}: {body}"
                );
            }
        }
    }
}

/// tests/test_project_r2_proposal.py::test_mysql_r2_of_a_form_that_0111_compiled_does_not_change
///
/// `main` emits each form as compile_query did (the replay compares `_main_emits` and the
/// emission document with 0.2.3's), and both calls keep the form's refusal.
#[test]
fn test_mysql_r2_of_a_form_that_0111_compiled_does_not_change() {
    let nodes = replay("test_mysql_r2_of_a_form_that_0111_compiled_does_not_change");
    assert!(nodes.len() > 15, "{}", nodes.len());
    for (node, outcomes, replay) in &nodes {
        let query = replay.queries[0].as_ref().expect("query");
        assert_eq!(query._main_emits, Some(true), "{node}");
        let refusals = r2(outcomes);
        assert_eq!(refusals.len(), 2, "{node}");
        assert_eq!(refusals[0], refusals[1], "{node}");
        // `main` (pairing closed) emits it byte for byte as compile_query recorded it.
        let root = replay.roots[0].to_str().expect("UTF-8");
        let p = |text: &str| pyvalue::PyStr::from(text);
        let (outcome, ..) = closed(|| {
            emit_live(
                &p(root),
                &p("main.pietto"),
                &query._kind,
                &p("result"),
                "mysql",
                &p("contract.json"),
                &[],
                "preserve",
            )
        })
        .expect("emit_live");
        assert_eq!(
            Some(serialize_emission(&outcome)),
            query._emission,
            "{node}"
        );
    }
}

/// tests/test_project_r2_proposal.py::test_postgresql_r2_refuses_a_first_page_it_does_not_read
#[test]
fn test_postgresql_r2_refuses_a_first_page_it_does_not_read() {
    const FORMS: &[(&str, bool)] = &[
        ("S06_nullsafe_join", false),
        ("same_value_where", false),
        ("upper", false),
        ("case", false),
        ("cast", false),
        ("between", false),
        ("S06_equality_join", true),
    ];
    let nodes = replay("test_postgresql_r2_refuses_a_first_page_it_does_not_read");
    assert_eq!(nodes.len(), FORMS.len());
    for (node, outcomes, _) in &nodes {
        let (_, reads) = *FORMS.iter().find(|(f, _)| *f == param(node)).expect("form");
        let refusal = if reads { workspace() } else { native_sql() };
        let trust = if reads {
            (
                "PIE-R1008".to_owned(),
                Some("recovery_trust_mismatch".to_owned()),
            )
        } else {
            refusal.clone()
        };
        let refusals = r2(outcomes);
        assert_eq!(refusals[..4], vec![refusal.clone(); 4][..], "{node}");
        assert_eq!(refusals[5], trust, "{node}");
        assert_eq!(refusals.len(), 6, "{node}");
    }
}

/// `_first_page_on_mysql`'s check of one refined value: the stage and reason of the first
/// refusal at page sizes 1 and 1000, or `read`.
fn first_page_on_mysql(value: &RefinedQuery) -> (String, Option<String>) {
    assert!(!_compiled_now(&value.original).expect("_compiled_now"));
    for size in [1, 1000] {
        let (statement, controls) = match page_syntax(value, None, size) {
            Ok(page) => page,
            Err(error) => return ("syntax".to_owned(), Some(error.message)),
        };
        let native = match render(&Arc::new(statement), &value.original, &controls, None, None) {
            Ok(native) => native,
            Err(error) => return ("render".to_owned(), Some(error.message)),
        };
        if let Err(error) = verify_native(&native, value, None, Some(size), None) {
            return ("verify".to_owned(), Some(error.message));
        }
    }
    ("read".to_owned(), None)
}

/// The R2 preparation of a replayed query with its save call's values and parameters.
fn refined(replay: &Replay, save: &pyvalue::json::Value) -> Arc<RefinedQuery> {
    let query = replay.queries[0].clone().expect("query");
    let Template::Live(template) = &query._template else {
        panic!("live")
    };
    let args = get(save, "args");
    let Value::Tuple(values) = replay.value(get(args, "values")) else {
        panic!("values")
    };
    let supplied: Vec<_> = (template.slots.iter().cloned())
        .zip(values.iter().map(|v| v.py_value()))
        .collect();
    let named: Option<Vec<_>> = match replay.value(get(args, "parameters")) {
        Value::Dict(pairs) => Some(
            (template.parameters.iter())
                .map(|parameter| {
                    let (_, value) = (pairs.iter())
                        .find(|(name, _)| matches!(name, Value::Str(n) if n.as_str() == Some(parameter.name.as_str())))
                        .expect("a parameter value");
                    (parameter.clone(), value.py_value())
                })
                .collect(),
        ),
        _ => None,
    };
    let binding = bind_values(template, &supplied, named.as_deref()).expect("bind_values");
    let inputs: Vec<R2SourceInput> = match replay.value(get(args, "source_requirements")) {
        Value::Tuple(items) => (items.iter())
            .map(|item| match item {
                Value::Object(Instance::R2SourceInput(input)) => (**input).clone(),
                other => panic!("{other:?}"),
            })
            .collect(),
        other => panic!("{other:?}"),
    };
    let prepared = prepare_live_refinement(
        &query._origin,
        template,
        query._main_emits,
        &binding,
        &inputs,
    )
    .expect("prepare_live_refinement");
    prepared.refinement.clone()
}

/// tests/test_project_r2_proposal.py::test_mysql_r2_first_page_of_a_measured_form_is_as_predicted
///
/// Python replaces `_readable_first_page` with D77.80's check made on MySQL too (an inject
/// stub, INDEX §4): here the replay asserts both calls reach the workspace without that check,
/// then makes the same check (`page_syntax`, `render`, `verify_native` at sizes 1 and 1000) on the
/// refinement R2 prepares from the same binding and asserts each prediction's stage and reason; a
/// refused page is what the stub turns into REFINEMENT_NATIVE_SQL.
#[test]
fn test_mysql_r2_first_page_of_a_measured_form_is_as_predicted() {
    let verify = ("verify", "REFINEMENT_NATIVE_SQL");
    let render_ = ("render", "REFINEMENT_NATIVE_SQL");
    let predicted = |form: &str| -> Option<(&str, &str)> {
        match form {
            "U17" => Some(("verify", "REFINEMENT_SCALAR")),
            "P01" | "P03" | "P04" | "P05" | "P06" | "P07" | "P10" => Some(render_),
            "P02" | "P08" | "P09" => Some(verify),
            form if form.starts_with('U') => Some(verify),
            form if form.starts_with('R') || form.starts_with('Q') => None,
            other => panic!("form {other}"),
        }
    };
    let nodes = nodes("test_mysql_r2_first_page_of_a_measured_form_is_as_predicted");
    assert_eq!(nodes.len(), 48, "D19 and D19P forms");
    for (node, records) in &nodes {
        let mut replay = Replay::new();
        let results = replay.run(records);
        let query = replay.queries[0].as_ref().expect("query");
        assert_eq!(query._main_emits, Some(true), "{node}");
        assert!(query._emission.is_some(), "{node}");
        // Without the stub: both calls go on to the workspace.
        let (save, _) = (results.iter())
            .find(|(r, _)| text(get(r, "kind")) == "save")
            .expect("a save");
        for (record, actual) in &results[1..3] {
            assert_eq!(*actual, workspace(), "{node}");
            assert_eq!(*actual, recorded(record), "{node}");
        }
        // With it: the recorded outcomes of the second pair are the stub's verdict.
        let unread = predicted(param(node));
        let want = if unread.is_some() {
            native_sql()
        } else {
            workspace()
        };
        for (record, _) in &results[3..5] {
            assert_eq!(recorded(record), want, "{node}");
        }
        let (stage, reason) = first_page_on_mysql(&refined(&replay, save));
        match unread {
            None => assert_eq!((stage.as_str(), reason), ("read", None), "{node}"),
            Some((want_stage, want_reason)) => {
                assert_eq!(
                    (stage.as_str(), reason.as_deref()),
                    (want_stage, Some(want_reason)),
                    "{node}"
                )
            }
        }
    }
}

/// tests/test_project_r2_proposal.py::test_mysql_r2_decides_each_query_of_a_module_alone
#[test]
fn test_mysql_r2_decides_each_query_of_a_module_alone() {
    let nodes = replay("test_mysql_r2_decides_each_query_of_a_module_alone");
    let [(_, outcomes, replay)] = &nodes[..] else {
        panic!("one node")
    };
    assert_eq!(replay.queries.len(), 2);
    assert_eq!(
        r2(outcomes),
        [unqualified(), unqualified(), workspace(), workspace()]
    );
}

/// tests/test_project_r2_proposal.py::test_mysql_r2_keeps_each_earlier_refusal_and_checks_an_unbound_recover
#[test]
fn test_mysql_r2_keeps_each_earlier_refusal_and_checks_an_unbound_recover() {
    let nodes = replay("test_mysql_r2_keeps_each_earlier_refusal_and_checks_an_unbound_recover");
    let [(_, outcomes, _)] = &nodes[..] else {
        panic!("one node")
    };
    let refusals = r2(outcomes);
    let earlier = [
        "PUBLIC_R2_STATEMENT_SNAPSHOT",
        "REFINEMENT_COMPARISON_DOMAIN",
        "MEANING_OUTPUT",
    ];
    for (index, detail) in earlier.into_iter().enumerate() {
        assert_eq!(
            refusals[2 * index..2 * index + 2],
            [r1004(detail), r1004(detail)]
        );
    }
    // key, selected, typed and control with parameters that cannot bind: (save, recover) each.
    let recovered: Vec<&Outcome> = refusals[6..].iter().skip(1).step_by(2).collect();
    assert_eq!(
        recovered,
        [&unqualified(), &unqualified(), &unqualified(), &workspace()]
    );
    assert_eq!(refusals.len(), 14);
}

/// tests/test_project_r2_proposal.py::test_mysql_r2_refuses_an_e4b_order_key_by_its_comparison_domain
#[test]
fn test_mysql_r2_refuses_an_e4b_order_key_by_its_comparison_domain() {
    let nodes = replay("test_mysql_r2_refuses_an_e4b_order_key_by_its_comparison_domain");
    let [(_, outcomes, replay)] = &nodes[..] else {
        panic!("one node")
    };
    assert_eq!(
        replay.queries[0].as_ref().expect("query")._main_emits,
        Some(false)
    );
    let refusals = r2(outcomes);
    let domain = r1004("REFINEMENT_COMPARISON_DOMAIN");
    assert_eq!(refusals[..2], [domain.clone(), domain]);
    assert_eq!(refusals[3], unqualified());
    assert_eq!(refusals.len(), 4);
}

/// tests/test_project_r2_proposal.py::test_mysql_r2_refuses_an_e4b_computed_key_as_a_computed_key
#[test]
fn test_mysql_r2_refuses_an_e4b_computed_key_as_a_computed_key() {
    let nodes = replay("test_mysql_r2_refuses_an_e4b_computed_key_as_a_computed_key");
    let [(_, outcomes, replay)] = &nodes[..] else {
        panic!("one node")
    };
    assert_eq!(
        replay.queries[0].as_ref().expect("query")._main_emits,
        Some(false)
    );
    let key = r1004("PUBLIC_R2_COMPUTED_GROUP_KEY");
    assert_eq!(r2(outcomes), [key.clone(), key]);
}

/// tests/test_project_r2_proposal.py::test_mysql_r2_checks_the_form_after_its_other_checks
///
/// The loaded bundle is this crate's `export_bundle` + `load_bundle` of the compiled query, as
/// the test makes it; the empty and renamed declarations are the recorded calls'.
#[test]
fn test_mysql_r2_checks_the_form_after_its_other_checks() {
    let nodes = nodes("test_mysql_r2_checks_the_form_after_its_other_checks");
    let [(node, records)] = &nodes[..] else {
        panic!("one node")
    };
    let mut replay = Replay::new();
    let results = replay.run(records);
    let query = Value::Object(Instance::CompiledQuery(
        replay.queries[0].clone().expect("query"),
    ));
    let bundle = export_bundle(&query).expect("export_bundle");
    let s = |text: &str| Value::Str(pyvalue::PyStr::from(text));
    let loaded = load_bundle(
        &Value::Bytes(bundle.payload.clone()),
        &s(&bundle.pin),
        &s(&bundle.producer),
        &s(&bundle.compatibility),
        supported(),
    )
    .expect("load_bundle");
    let loaded = Value::Object(Instance::CompiledQuery(loaded));
    let mut refusals = vec![];
    for record in records.iter().filter(|r| text(get(r, "kind")) != "compile") {
        let bundled = foreign_query(record);
        let actual = if bundled {
            replay.call(record, Some(&loaded))
        } else {
            let (_, actual) = (results.iter())
                .find(|(r, _)| get(r, "call") == get(record, "call"))
                .expect("replayed");
            actual.clone()
        };
        assert_eq!(
            actual,
            recorded(record),
            "{node}: call {:?}",
            get(record, "call")
        );
        refusals.push(actual);
    }
    let expected = [
        "PUBLIC_R2_LIVE_QUERY",
        "PUBLIC_R2_SOURCE_CLOSURE",
        "PUBLIC_R2_SOURCE_ORDER",
    ];
    for (index, detail) in expected.into_iter().enumerate() {
        assert_eq!(
            refusals[2 * index..2 * index + 2],
            [r1004(detail), r1004(detail)]
        );
    }
    assert_eq!(refusals[7], unqualified());
    assert_eq!(refusals.len(), 8);
}

/// tests/test_project_r2_proposal.py::test_mysql_r2_refuses_a_query_whose_main_derivation_fails
///
/// The forged query is the compiled one with `_main_emits = None` (`object.__new__` plus every
/// slot copied); Python's other one comes from a `main` derivation it makes fail by replacing
/// `_emit_owner` (an inject stub without a Rust seam): it compiles to `(_main_emits, emission) ==
/// (False, query.emission)`, which is the same query with `_main_emits = Some(false)`, forged here
/// the same way. Both are refused as unqualified.
#[test]
fn test_mysql_r2_refuses_a_query_whose_main_derivation_fails() {
    let nodes = nodes("test_mysql_r2_refuses_a_query_whose_main_derivation_fails");
    assert_eq!(nodes.len(), 2);
    for (node, records) in &nodes {
        let mut replay = Replay::new();
        let _ = replay.run(&records[..1]);
        let query = replay.queries[0].clone().expect("query");
        assert_eq!(query._main_emits, Some(true), "{node}");
        let forged = |main_emits: Option<bool>| {
            Value::Object(Instance::CompiledQuery(Arc::new(CompiledQuery {
                _template: query._template.clone(),
                _origin: query._origin.clone(),
                _emission: query._emission.clone(),
                _main_emits: main_emits,
                _module: query._module.clone(),
                _kind: query._kind.clone(),
                _name: query._name.clone(),
                _dialect: query._dialect.clone(),
                _release: query._release.clone(),
                _literal_policy: query._literal_policy.clone(),
                _slots: query._slots.clone(),
                _parameters: query._parameters.clone(),
                _package_root: query._package_root,
                _inputs: query._inputs.clone(),
                _bundled: Default::default(),
            })))
        };
        let r2_calls: Vec<&pyvalue::json::Value> = (records.iter())
            .filter(|r| matches!(text(get(r, "kind")).as_str(), "save" | "recover"))
            .collect();
        assert_eq!(r2_calls.len(), 4, "{node}");
        for (record, main_emits) in r2_calls.iter().zip([Some(false), Some(false), None, None]) {
            let actual = replay.call(record, Some(&forged(main_emits)));
            assert_eq!(actual, unqualified(), "{node}");
            assert_eq!(actual, recorded(record), "{node}");
        }
    }
}

/// tests/test_project_r2_proposal.py::test_only_a_verified_mysql_compile_derives_as_main
///
/// Python counts `_emit_owner` and `_prepare_emission_context` calls (inject counters without a
/// Rust seam); the replay asserts what those derivations decide: the MySQL S05 form does not emit as main,
/// the PostgreSQL twins have no `main` verdict (`_main_emits is None`), and their R2 refusals.
#[test]
fn test_only_a_verified_mysql_compile_derives_as_main() {
    let nodes = replay("test_only_a_verified_mysql_compile_derives_as_main");
    let [(_, outcomes, replay)] = &nodes[..] else {
        panic!("one node")
    };
    let queries: Vec<Option<bool>> = (replay.queries.iter())
        .map(|q| q.as_ref().expect("query")._main_emits)
        .collect();
    assert_eq!(queries, [Some(false), None, None]);
    assert_eq!(
        r2(outcomes),
        [native_sql(), native_sql(), workspace(), workspace()]
    );
}

/// tests/test_project_r2_proposal.py::test_retained_requirements_preserve_compiled_source_order
///
/// Python stubs `verify_requirement` over a two-source stand-in artifact; here the artifact is
/// a real two-source compile (the recorded `test_mysql_r2_checks_the_form_after_its_other_checks`
/// project has one source, so the first form of `test_postgresql_r2_refuses_a_first_page_it_does_not_read`,
/// a JOIN of two, is used), whose real `verify_requirement` admits the declarations.
#[test]
fn test_retained_requirements_preserve_compiled_source_order() {
    let nodes = nodes("test_postgresql_r2_refuses_a_first_page_it_does_not_read");
    let (_, records) = (nodes.iter())
        .find(|(node, _)| param(node) == "S06_nullsafe_join")
        .expect("node");
    let mut replay = Replay::new();
    let query = replay.compile(&records[0]).expect("compile");
    let Template::Live(template) = &query._template else {
        panic!("live")
    };
    let sources = template.artifact.fields().sources().to_vec();
    assert_eq!(sources.len(), 2);
    let input = |namespace: &str, name: &str| R2SourceInput {
        namespace: namespace.to_owned(),
        name: name.to_owned(),
        provider: "provider".to_owned(),
        version: "v1".to_owned(),
        revision: "r1".to_owned(),
        registry_namespace: namespace.to_owned(),
        registry_name: "registry".to_owned(),
        definition: "SELECT 1".to_owned(),
        token_columns: vec!["id".to_owned()],
        role: "pietto_query".to_owned(),
        provider_guarantee: "retained".to_owned(),
    };
    let ordered: Vec<_> = sources
        .iter()
        .map(|s| input(&s.namespace, &s.name))
        .collect();
    let requirements = retained_requirements(&template.artifact, &ordered).expect("retained");
    let kept: Vec<_> = requirements
        .iter()
        .map(|r| (r.source.namespace.clone(), r.source.name.clone()))
        .collect();
    let want: Vec<_> = sources
        .iter()
        .map(|s| (s.namespace.clone(), s.name.clone()))
        .collect();
    assert_eq!(kept, want);
    let reversed: Vec<_> = ordered.iter().rev().cloned().collect();
    let refused = retained_requirements(&template.artifact, &reversed).expect_err("refused");
    assert_eq!(
        (refused.class, refused.message.as_str()),
        ("ValueError", "PUBLIC_R2_SOURCE_ORDER")
    );
}

/// tests/test_project_r2_proposal.py::test_live_refinement_refuses_bundle_and_fixes_tie_policy
///
/// Python stubs `retained_requirements` and `prepare_live_r2_refinement` under duck-typed
/// queries; here both run for real on a compiled PostgreSQL query: a `bundle` origin is refused
/// before either, and a live one returns the template it was given with a witness prepared
/// without `reanchor`.
#[test]
fn test_live_refinement_refuses_bundle_and_fixes_tie_policy() {
    let nodes = nodes("test_r2_reads_now_on_postgres");
    let (_, records) = (nodes.iter())
        .find(|(node, _)| param(node) == "seen")
        .expect("node");
    let mut replay = Replay::new();
    let results = replay.run(records);
    let query = replay.queries[0].clone().expect("query");
    let Template::Live(template) = &query._template else {
        panic!("live")
    };
    let (prepare, _) = (results.iter())
        .find(|(r, _)| text(get(r, "kind")) == "prepare")
        .expect("prepare");
    let supplied: Vec<_> = (template.slots.iter().cloned())
        .zip(match get(prepare, "values") {
            pyvalue::json::Value::Object(values) => match &values[0].1 {
                pyvalue::json::Value::Array(items) => {
                    items.iter().map(py_value).collect::<Vec<_>>()
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        })
        .collect();
    let binding = bind_values(template, &supplied, None).expect("bind");
    let inputs: Vec<R2SourceInput> = match get(prepare, "inputs") {
        pyvalue::json::Value::Object(inputs) => match &inputs[0].1 {
            pyvalue::json::Value::Array(items) => {
                items.iter().map(|i| r2_input(get(i, "fields"))).collect()
            }
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    let refused = prepare_live_refinement("bundle", template, query._main_emits, &binding, &inputs)
        .expect_err("bundle");
    assert_eq!(refused.message, "PUBLIC_R2_LIVE_QUERY");
    let prepared = prepare_live_refinement("live", template, query._main_emits, &binding, &inputs)
        .expect("live");
    assert!(Arc::ptr_eq(&prepared.template, template));
    let witness = prepared.witness.as_ref().expect("witness");
    assert!(!witness.reanchored);
    assert!(Arc::ptr_eq(&witness.binding, &binding));
}

/// tests/test_project_r2_proposal.py::test_live_witness_refuses_plain_copied_and_mismatched_requests
///
/// The replay covers its preparation and the two declaration refusals (`inputs[:-1]`:
/// PUBLIC_R2_SOURCE_CLOSURE; a renamed first input: PUBLIC_R2_SOURCE_ORDER). Its owner half is
/// pietto-exec's existing forge of the same records: `tests/live_r2_oracle.rs`
/// `live_r2_refinements_match_the_oracle` (a copied `LiveR2Witness` and one over a rebound
/// binding, each refused by `verify_live_r2_witness` as the oracle: PUBLIC_R2_WITNESS) and
/// `compiled_owner_facts` (a refined request without a witness: COMPILED_REFINEMENT_MODE_REQUIRED).
#[test]
fn test_live_witness_refuses_plain_copied_and_mismatched_requests() {
    let nodes = replay("test_live_witness_refuses_plain_copied_and_mismatched_requests");
    let [(_, outcomes, _)] = &nodes[..] else {
        panic!("one node")
    };
    assert_eq!(
        calls(outcomes, "prepare"),
        [
            &ok_prepared(),
            &value_error("PUBLIC_R2_SOURCE_CLOSURE"),
            &value_error("PUBLIC_R2_SOURCE_ORDER")
        ]
    );
}
