//! `tests/test_sql_emission_verification.py`: window frame claims and offsets forged past the
//! builder meet the independent verifier.

use std::sync::Arc;

use pietto_emit::_project::forge_hooks::patch;
use pietto_emit::_project::project_sql_emission::EmissionArtifact;
use pietto_emit::_project::project_sql_emission::EmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_aggregation::{AggregateOrigin, Problem};
use pietto_emit::_project::project_sql_emission_ast::{
    GeneratedRequirement, RowBody, RowColumn, RowStageUse, SQLRowQuery, Scan, Unit,
    build_row_requirements,
};
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionRequest, inspect_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_paired::closed;
use pietto_emit::_project::project_sql_emission_rendering::render_row_sql;
use pietto_emit::_project::project_sql_emission_results::{RowResultBody, RowResultUse};
use pietto_emit::_project::project_sql_emission_rows::{Dict, Realization, RowValue, StageColumn};
use pietto_emit::_project::project_sql_emission_verification::{
    _range_thresholds_exact, _window_integer_result, verify_project_sql_emission, verify_row_query,
};
use pietto_emit::_project::project_sql_emission_windows::{
    FrameGuard, WindowArgument, WindowColumn, WindowDefinition, WindowFrameSpec, WindowOrderItem,
    WindowSpecification, WindowStage, integer_value_result, range_arithmetic_problem,
};
use pietto_emit::py::{
    BoolOrStr, SQLRowQueryOrCompiledSQLQuery, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query,
};
use pietto_semantic::semantic::window_semantics::FrameSide;
use pyvalue::json::{Key, Value};

use crate::forge::{
    Case, Record, artifact_with, build_case, cases, document, emission_issues, field, param,
    records, units,
};
use crate::{forge_l5fp_emit2::FIXTURE, graft};

const FILE: &str = "test_sql_emission_verification";
const I64_MIN: i64 = i64::MIN;
const I64_MAX: i64 = i64::MAX;

/// A real ORDER BY `id` window key of a verified range-window build (`_range_artifact`'s
/// recorded project), whose read the passing cases re-carry (Python's `_key_read`).
fn real_order_item() -> Arc<WindowOrderItem> {
    let record = (records(FIXTURE).into_iter())
        .find(|record| {
            record.test.contains(
                "test_coordinated_unsafe_offsets_and_intervals_meet_the_independent_walk[postgres]",
            )
        })
        .expect("the recorded range window");
    let case = build_case(&record);
    for unit in units(case.query()) {
        let window = match &unit {
            Unit::Row(body) => body.window.clone(),
            _ => None,
        };
        let orders = (window.iter())
            .flat_map(|stage| stage.columns.iter())
            .find_map(|column| column.specification.orders.first().cloned());
        if let Some(order) = orders {
            return order;
        }
    }
    panic!("no ordered window column")
}

/// `_key_read(low, high, kind).realization`.
fn key_realization((low, high): (i64, i64), kind: &str) -> Arc<Realization> {
    let domain = Dict::from([
        ("kind".to_owned(), text("int_range")),
        ("min".to_owned(), text(&low.to_string())),
        ("max".to_owned(), text(&high.to_string())),
    ]);
    Arc::new(Realization::new(
        "Int",
        Dict::from([("kind".to_owned(), text(kind))]),
        BoolOrStr::Bool(false),
        domain,
        Some((low, high)),
    ))
}

fn text(value: &str) -> Value {
    Value::Str(value.into())
}

/// `WindowOrderItem(0, read, direction, nulls, None)` over the real binding, its read carrying
/// `realization`.
fn order_over(
    real: &WindowOrderItem,
    realization: Arc<Realization>,
    direction: &str,
) -> Arc<WindowOrderItem> {
    Arc::new(WindowOrderItem {
        position: 0,
        read: Arc::new(graft!(real.read, realization = Some(realization))),
        direction: direction.to_owned(),
        nulls: real.nulls,
        binding: real.binding.clone(),
    })
}

/// `WindowOrderItem(0, _key_read(low, high), direction, None, None)` over the real binding.
fn key(real: &WindowOrderItem, domain: (i64, i64), direction: &str) -> Arc<WindowOrderItem> {
    order_over(real, key_realization(domain, "pg_int8"), direction)
}

/// tests/test_sql_emission_verification.py::test_range_thresholds_are_direction_sensitive_and_inclusive
#[test]
fn test_range_thresholds_are_direction_sensitive_and_inclusive() {
    let preceding_1 = "range between 1 preceding and current row";
    let following_1 = "range between current row and 1 following";
    #[rustfmt::skip]
    let table: [((i64, i64), &str, &str, bool); 14] = [
        ((I64_MIN, I64_MIN + 2), "id", preceding_1, false),
        ((I64_MIN, I64_MIN + 2), "id", following_1, true),
        ((I64_MIN, I64_MIN + 2), "id desc", preceding_1, true),
        ((I64_MIN, I64_MIN + 2), "id desc", following_1, false),
        ((I64_MAX - 2, I64_MAX), "id", preceding_1, true),
        ((I64_MAX - 2, I64_MAX), "id", following_1, false),
        ((I64_MAX - 2, I64_MAX), "id desc", preceding_1, false),
        ((I64_MAX - 2, I64_MAX), "id desc", following_1, true),
        ((I64_MIN, I64_MAX), "id", "range between 0 preceding and 0 following", true),
        ((I64_MIN + 1, 0), "id", preceding_1, true),
        ((0, I64_MAX - 7), "id", "range between 5 preceding and 7 following", true),
        ((0, I64_MAX - 6), "id", "range between 5 preceding and 7 following", false),
        ((I64_MIN + 5, 0), "id", "range between 5 preceding and 5 preceding", true),
        ((I64_MIN + 4, 0), "id", "range between 5 preceding and 5 preceding", false),
    ];
    let real = real_order_item();
    let frame = WindowFrameSpec {
        unit: "range".into(),
        start: ("current_row".into(), String::new()),
        end: ("current_row".into(), String::new()),
        exclusion: None,
        parameters: [None, None],
    };
    for (domain, order, text, passes) in table.iter().filter(|row| row.3) {
        assert!(passes);
        let direction = if order.ends_with(" desc") {
            "desc"
        } else {
            "asc"
        };
        let offsets: Vec<(&str, i64)> = if text.contains("0 preceding and 0 following") {
            vec![("offset_preceding", 0), ("offset_following", 0)]
        } else if text.contains("5 preceding and 7 following") {
            vec![("offset_preceding", 5), ("offset_following", 7)]
        } else if text.contains("5 preceding") {
            vec![("offset_preceding", 5)]
        } else if text.contains("1 preceding") {
            vec![("offset_preceding", 1)]
        } else {
            vec![("offset_following", 1)]
        };
        let keys = [key(&real, *domain, direction)];
        let wide: Vec<(String, i128)> = (offsets.iter())
            .map(|(kind, offset)| ((*kind).to_owned(), i128::from(*offset)))
            .collect();
        assert_eq!(
            range_arithmetic_problem(Some(&frame), &wide, &keys),
            None,
            "{domain:?} {order} {text}"
        );
        let exact: Vec<(String, i64)> = (offsets.iter())
            .map(|(kind, offset)| ((*kind).to_owned(), *offset))
            .collect();
        assert!(
            _range_thresholds_exact("range", &exact, &keys),
            "{domain:?} {order} {text}"
        );
    }
    // The refused rows run the whole build (each target): the builder's boundary law refuses.
    let refused = cases(
        FIXTURE,
        FILE,
        "test_range_thresholds_are_direction_sensitive_and_inclusive",
    );
    assert_eq!(refused.len(), 2 * table.iter().filter(|row| !row.3).count());
    for (id, calls) in refused {
        let case = build_case(&calls[0]);
        let blockers: Vec<(&str, &str)> = (case.outcome.blockers.iter())
            .map(|blocker| (blocker.code.as_str(), blocker.detail.as_str()))
            .collect();
        assert_eq!(
            blockers,
            [("PIE-B1002", "window_range_boundary_out_of_range")],
            "{id}"
        );
    }
}

// ---- Shared shapes of the ports below. ----

/// One drift of a window specification (`_drift_frame`'s `change`).
type SpecificationChange = dyn Fn(&WindowSpecification) -> WindowSpecification;
/// One drift of a window result's realization (`_with_window_result`'s `change`).
type RealizationChange = dyn Fn(&Realization) -> Realization;

const PLAN: &str = "plan_ast_correspondence";

/// `_refusal(outcome)`.
fn refusal(case: &Case) -> Vec<(String, String)> {
    (case.outcome.blockers.iter())
        .map(|b| (b.code.clone(), b.detail.clone()))
        .collect()
}

/// A BLOCKED outcome without an artifact whose only blocker is the plan walk's.
fn assert_plan_blocked(case: &Case, id: &str) {
    assert_eq!(case.outcome.status, "BLOCKED", "{id}");
    assert!(case.outcome.artifact.is_none(), "{id}");
    assert_eq!(
        refusal(case),
        [("PIE-B1008".to_owned(), format!("internal_{PLAN}"))],
        "{id}"
    );
}

/// `verify_project_sql_emission(artifact, request).issues` of an artifact copy.
fn issues(artifact: EmissionArtifactBase) -> Vec<String> {
    let request = artifact.request.clone();
    let artifact: Arc<dyn EmissionArtifact> = Arc::new(artifact);
    verify_project_sql_emission(&artifact, &request).issues
}

fn row_query(query: &Query) -> &Arc<SQLRowQuery> {
    match query {
        Query::SQLRowQuery(query) => query,
        _ => panic!("a row query"),
    }
}

/// `replace(definition, specification=...)`.
fn definition_with(
    definition: &WindowDefinition,
    specification: Arc<WindowSpecification>,
) -> Arc<WindowDefinition> {
    Arc::new(WindowDefinition {
        index: definition.index,
        symbol: definition.symbol.clone(),
        label: definition.label.clone(),
        specification,
        named_use: definition.named_use.clone(),
    })
}

/// `replace(column, specification=..., column=...)`.
fn window_column_with(
    column: &WindowColumn,
    specification: Arc<WindowSpecification>,
    image: Arc<StageColumn>,
) -> Arc<WindowColumn> {
    Arc::new(WindowColumn {
        or_zero: column.or_zero,
        ordinal: column.ordinal,
        export: column.export.clone(),
        window: column.window.clone(),
        function: column.function.clone(),
        arguments: column.arguments.clone(),
        specification,
        inputs: column.inputs.clone(),
        symbol: column.symbol.clone(),
        label: column.label.clone(),
        column: image,
        selected: column.selected,
        argument_cast: column.argument_cast.clone(),
        result_cast: column.result_cast.clone(),
        guard: column.guard.clone(),
    })
}

/// `replace(stage, definitions=..., columns=...)`.
fn stage_with(
    stage: &WindowStage,
    definitions: Vec<Arc<WindowDefinition>>,
    columns: Vec<Arc<WindowColumn>>,
) -> Arc<WindowStage> {
    Arc::new(WindowStage {
        r#ref: stage.r#ref.clone(),
        definitions,
        columns,
    })
}

/// The body with each window column changed and its stage listing the changed columns
/// (`_drift_frame`'s and `_with_window_result`'s `body_change`).
fn change_window_columns(
    body: &RowBody,
    change: &dyn Fn(&WindowColumn) -> Option<Arc<WindowColumn>>,
) -> RowBody {
    let stage = body.window.as_ref().expect("a window stage");
    let columns: Vec<RowColumn> = (body.columns.iter())
        .map(|column| match column {
            RowColumn::Window(window) => {
                RowColumn::Window(change(window).unwrap_or_else(|| window.clone()))
            }
            other => other.clone(),
        })
        .collect();
    let windows = (columns.iter())
        .filter_map(|column| match column {
            RowColumn::Window(window) => Some(window.clone()),
            _ => None,
        })
        .collect();
    let window = stage_with(stage, stage.definitions.clone(), windows);
    graft!(body, columns = columns, window = Some(window))
}

/// The unit reads `new` where it read `old`.
fn relink(unit: &mut Unit, old: &Arc<RowBody>, new: &Arc<RowBody>) {
    match unit {
        Unit::Row(body) => {
            if let Scan::Stage(scan) = &body.scan
                && scan.body == *old
            {
                let scan = Scan::Stage(Arc::new(RowStageUse {
                    body: new.clone(),
                    ..(**scan).clone()
                }));
                *unit = Unit::Row(Arc::new(RowBody {
                    scan,
                    ..(**body).clone()
                }));
            }
        }
        Unit::Result(body) if body.scan.body == *old => {
            let scan = Arc::new(RowResultUse {
                body: new.clone(),
                ..(*body.scan).clone()
            });
            *unit = Unit::Result(Arc::new(RowResultBody {
                scan,
                ..(**body).clone()
            }));
        }
        _ => {}
    }
}

/// `_with_stage(artifact, change)`: coordinated drift of the first windowed body, its SQL bytes,
/// ranges and both denominators rebuilt.
fn with_stage(case: &Case, change: &dyn Fn(&RowBody) -> RowBody) -> EmissionArtifactBase {
    let artifact = case.artifact();
    let query = row_query(&artifact.ast);
    let mut bodies = query.bodies.clone();
    let index = (bodies.iter())
        .position(|unit| matches!(unit, Unit::Row(body) if body.window.is_some()))
        .expect("a windowed body");
    let Unit::Row(body) = &bodies[index] else {
        unreachable!()
    };
    let (old, new) = (body.clone(), Arc::new(change(body)));
    bodies[index] = Unit::Row(new.clone());
    for unit in &mut bodies[index + 1..] {
        relink(unit, &old, &new);
    }
    let drifted = Arc::new(SQLRowQuery {
        request: query.request.clone(),
        bodies,
        nodes: query.nodes,
        written: Default::default(),
    });
    let rendered = render_row_sql(
        &case.ast,
        &SQLRowQueryOrCompiledSQLQuery::SQLRowQuery(drifted.clone()),
    )
    .expect("rendered");
    let drifted = Query::SQLRowQuery(drifted);
    let (original, generated) = build_row_requirements(&case.ast, &artifact.request, &drifted);
    let mut changed = artifact_with(artifact, Some(rendered), Some(drifted));
    changed.original_requirements = original;
    changed.generated_requirements = generated;
    changed
}

fn copy_generated(item: &GeneratedRequirement) -> GeneratedRequirement {
    GeneratedRequirement {
        kind: item.kind.clone(),
        subject: item.subject.clone(),
        rule: item.rule.clone(),
        premises: item.premises.clone(),
        evidence: item.evidence.clone(),
    }
}

fn with_generated(
    artifact: &EmissionArtifactBase,
    generated: Vec<GeneratedRequirement>,
) -> EmissionArtifactBase {
    let mut changed = artifact_with(artifact, None, None);
    changed.generated_requirements = generated;
    changed
}

fn targets(id: &str) -> &'static str {
    param(id, &["postgres", "mysql"])
}

// ---- G1: named declaration identity versus use-local specification. ----

/// `_swap_definitions`: the first two definitions trade specifications.
fn swap_definitions(body: &RowBody) -> RowBody {
    let stage = body.window.as_ref().expect("a window stage");
    let (first, second) = (&stage.definitions[0], &stage.definitions[1]);
    let mut definitions = vec![
        definition_with(first, second.specification.clone()),
        definition_with(second, first.specification.clone()),
    ];
    definitions.extend(stage.definitions[2..].iter().cloned());
    let window = stage_with(stage, definitions, stage.columns.clone());
    graft!(body, window = Some(window))
}

/// `_one_definition_for_all`: every named use points at the first definition, the only one kept.
fn one_definition_for_all(body: &RowBody) -> RowBody {
    let stage = body.window.as_ref().expect("a window stage");
    let symbol = stage.definitions[0].symbol.clone();
    let retargeted = change_window_columns(body, &|column| {
        let specification = &column.specification;
        specification.symbol.as_ref()?;
        let changed = Arc::new(WindowSpecification {
            symbol: Some(symbol.clone()),
            ..(**specification).clone()
        });
        Some(window_column_with(column, changed, column.column.clone()))
    });
    let window = retargeted.window.as_ref().expect("a window stage");
    let window = stage_with(
        window,
        stage.definitions[..1].to_vec(),
        window.columns.clone(),
    );
    graft!(retargeted, window = Some(window))
}

/// tests/test_sql_emission_verification.py::test_wrong_named_definitions_meet_the_independent_walk
#[test]
fn test_wrong_named_definitions_meet_the_independent_walk() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_wrong_named_definitions_meet_the_independent_walk",
    );
    assert_eq!(all.len(), 4, "two targets by two mutations");
    for (id, calls) in all {
        let mutation: &dyn Fn(&RowBody) -> RowBody =
            match param(&id, &["_swap_definitions", "_one_definition_for_all"]) {
                "_swap_definitions" => &swap_definitions,
                _ => &one_definition_for_all,
            };
        let case = build_case(&calls[0]);
        let drifted = with_stage(&case, mutation);
        assert_ne!(drifted.rendered.sql, case.artifact().rendered.sql, "{id}");
        assert_eq!(issues(drifted), [PLAN], "{id}");
    }
}

/// tests/test_sql_emission_verification.py::test_a_first_use_collapse_constructor_fault_is_refused
///
/// `monkeypatch.setattr(windowing, "same_specification", lambda *_: True)`: the `forge-hooks`
/// end-to-end form (the builder shares every named use's first definition).
#[test]
fn test_a_first_use_collapse_constructor_fault_is_refused() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_first_use_collapse_constructor_fault_is_refused",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        let _patch = patch::<fn(&WindowSpecification, &WindowSpecification) -> bool>(
            "windowing.same_specification",
            |_, _| true,
        );
        assert_plan_blocked(&build_case(&calls[0]), &id);
    }
}

// ---- G3: R15-INT-OFFSET-V1. ----

/// tests/test_sql_emission_verification.py::test_missing_or_contradictory_key_domains_are_internal_evidence_faults
#[test]
fn test_missing_or_contradictory_key_domains_are_internal_evidence_faults() {
    let real = real_order_item();
    let frame = WindowFrameSpec {
        unit: "range".into(),
        start: ("offset_preceding".into(), String::new()),
        end: ("current_row".into(), String::new()),
        exclusion: None,
        parameters: [None, None],
    };
    let offsets = [("offset_preceding".to_owned(), 1_i64)];
    let wide = [("offset_preceding".to_owned(), 1_i128)];
    let empty = |kind: &str| {
        Arc::new(Realization::new(
            "Int",
            Dict::from([("kind".to_owned(), text(kind))]),
            BoolOrStr::Bool(false),
            Dict::new(),
            None,
        ))
    };
    let unusable = [
        empty("pg_int8"),
        empty("pg_numeric"),
        key_realization((5, 4), "pg_int8"),
    ];
    for realization in unusable {
        let order = [order_over(&real, realization, "asc")];
        assert_eq!(
            range_arithmetic_problem(Some(&frame), &wide, &order),
            Some((
                "PIE-B1004".to_owned(),
                "window_range_arithmetic_proof_missing".to_owned()
            ))
        );
        assert!(!_range_thresholds_exact("range", &offsets, &order));
    }
    let outside = [order_over(
        &real,
        key_realization((0, 40000), "pg_int2"),
        "asc",
    )];
    assert_eq!(
        range_arithmetic_problem(Some(&frame), &wide, &outside),
        Some((
            "PIE-B1002".to_owned(),
            "window_range_key_out_of_range".to_owned()
        ))
    );
    assert!(!_range_thresholds_exact("range", &offsets, &outside));
    // A narrow key's domain inside its storage admits a wider threshold.
    let narrow = [order_over(
        &real,
        key_realization((0, 10), "pg_int2"),
        "asc",
    )];
    let threshold = [("offset_preceding".to_owned(), 40000_i128)];
    assert_eq!(
        range_arithmetic_problem(Some(&frame), &threshold, &narrow),
        None
    );
}

/// `_requirement_mutations(generated)`.
fn requirement_mutations(generated: &[GeneratedRequirement]) -> Vec<Vec<GeneratedRequirement>> {
    let arithmetic = (generated.iter())
        .position(|g| g.kind == "window_range_arithmetic")
        .expect("an arithmetic requirement");
    let domain = arithmetic - 1;
    let copy =
        |items: &[GeneratedRequirement]| items.iter().map(copy_generated).collect::<Vec<_>>();
    let joined = |parts: Vec<Vec<GeneratedRequirement>>| parts.into_iter().flatten().collect();
    let premised = GeneratedRequirement {
        premises: generated[arithmetic].premises.clone(),
        ..copy_generated(&generated[domain])
    };
    vec![
        joined(vec![
            copy(&generated[..arithmetic]),
            copy(&generated[arithmetic + 1..]),
        ]),
        joined(vec![
            copy(&generated[..domain]),
            copy(&generated[domain + 1..]),
        ]),
        joined(vec![
            copy(&generated[..=arithmetic]),
            copy(&generated[arithmetic..=arithmetic]),
            copy(&generated[arithmetic + 1..]),
        ]),
        joined(vec![
            copy(&generated[..domain]),
            copy(&generated[arithmetic..=arithmetic]),
            copy(&generated[domain..=domain]),
            copy(&generated[arithmetic + 1..]),
        ]),
        joined(vec![
            copy(&generated[..domain]),
            vec![premised],
            copy(&generated[domain + 1..]),
        ]),
    ]
}

/// tests/test_sql_emission_verification.py::test_deleted_duplicated_reordered_or_misattributed_offset_claims_reject
///
/// The last half (requirements deleted from the serialized document, refused by the test-side
/// `_pietto_sql_emission.decode_public`) checks a test helper, not a crate invariant: it retires
/// with that helper (the 09:18Z harness-helper class).
#[test]
fn test_deleted_duplicated_reordered_or_misattributed_offset_claims_reject() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_deleted_duplicated_reordered_or_misattributed_offset_claims_reject",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        assert_eq!(calls.len(), 3, "{id}");
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        assert!(emission_issues(artifact).is_empty(), "{id}");
        for (index, mutated) in requirement_mutations(&artifact.generated_requirements)
            .into_iter()
            .enumerate()
        {
            assert!(
                !emission_issues(&with_generated(artifact, mutated)).is_empty(),
                "{id} mutation {index}"
            );
        }
        // Two uses: the first use's offset claim attributed to the second use.
        let two = build_case(&calls[1]);
        let two = two.artifact();
        let generated = &two.generated_requirements;
        let claims: Vec<usize> = (generated.iter().enumerate())
            .filter(|(_, g)| g.kind == "window_frame_offset_domain")
            .map(|(i, _)| i)
            .collect();
        assert_eq!(claims.len(), 2, "{id}");
        let mut swapped: Vec<GeneratedRequirement> = generated.iter().map(copy_generated).collect();
        swapped[claims[0]].subject = generated[claims[1]].subject.clone();
        assert!(
            !emission_issues(&with_generated(two, swapped)).is_empty(),
            "{id}"
        );
        assert_eq!(build_case(&calls[2]).outcome.status, "VERIFIED", "{id}");
    }
}

/// MySQL's test for a row beside the current one is part of the plan: a statement that drops it, or
/// asks on the other side, meets the independent walk.
#[test]
fn a_mysql_frame_without_its_guard_meets_the_independent_walk() {
    let test = "test_deleted_duplicated_reordered_or_misattributed_offset_claims_reject";
    let mut record = (records(FIXTURE).into_iter())
        .find(|r| r.test.contains(&format!("{test}[mysql]")))
        .expect("a recorded MySQL window");
    let main = record.files.get_mut("main.pietto").expect("the module");
    let (head, _) = main.split_once("query result:").expect("the query");
    *main = format!(
        "{head}query result:\n    from rows\n    select n = count(id) window(order by id rows between 2 preceding and 1 preceding)\n"
    );
    let case = build_case(&record);
    assert!(emission_issues(case.artifact()).is_empty());
    let other = Some(FrameGuard {
        side: FrameSide::After,
        parameter: None,
    });
    for guard in [None, other] {
        let drifted = with_stage(&case, &|body| {
            change_window_columns(body, &|column| {
                let mut changed = Arc::into_inner(window_column_with(
                    column,
                    column.specification.clone(),
                    column.column.clone(),
                ))
                .expect("its only owner");
                changed.guard = guard.clone();
                Some(Arc::new(changed))
            })
        });
        assert_ne!(drifted.rendered.sql, case.artifact().rendered.sql);
        assert_eq!(issues(drifted), [PLAN]);
    }
}

/// tests/test_sql_emission_verification.py::test_coordinated_unsafe_offsets_and_intervals_meet_the_independent_walk
#[test]
fn test_coordinated_unsafe_offsets_and_intervals_meet_the_independent_walk() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_coordinated_unsafe_offsets_and_intervals_meet_the_independent_walk",
    );
    assert_eq!(all.len(), 2);
    let unsafe_offset = |specification: &WindowSpecification| {
        let frame = specification.frame.as_ref().expect("a frame");
        let frame = Arc::new(WindowFrameSpec {
            unit: frame.unit.clone(),
            start: ("offset_preceding".into(), format!("{I64_MAX} PRECEDING")),
            end: frame.end.clone(),
            exclusion: frame.exclusion,
            parameters: [None, None],
        });
        WindowSpecification {
            frame: Some(frame),
            ..specification.clone()
        }
    };
    let reversed_direction = |specification: &WindowSpecification| {
        let orders = (specification.orders.iter())
            .map(|item| {
                Arc::new(WindowOrderItem {
                    position: item.position,
                    read: item.read.clone(),
                    direction: "desc".into(),
                    nulls: item.nulls,
                    binding: item.binding.clone(),
                })
            })
            .collect();
        WindowSpecification {
            orders,
            ..specification.clone()
        }
    };
    let false_interval = |specification: &WindowSpecification| {
        let item = &specification.orders[0];
        let realization = item.read.realization();
        let mut domain = Dict::new();
        domain.insert("kind".into(), text("int_range"));
        // The key holds each signed 64-bit integer, so only a narrower interval is false.
        domain.insert("min".into(), text("0"));
        domain.insert("max".into(), text("10"));
        let realization = Arc::new(graft!(realization, domain = domain));
        let read = Arc::new(graft!(item.read, realization = Some(realization)));
        let item = Arc::new(WindowOrderItem {
            position: item.position,
            read,
            direction: item.direction.clone(),
            nulls: item.nulls,
            binding: item.binding.clone(),
        });
        WindowSpecification {
            orders: vec![item],
            ..specification.clone()
        }
    };
    let changes: [(&str, &SpecificationChange); 3] = [
        ("unsafe_offset", &unsafe_offset),
        ("reversed_direction", &reversed_direction),
        ("false_interval", &false_interval),
    ];
    for (id, calls) in all {
        let case = build_case(&calls[0]);
        for (name, change) in changes {
            let drifted = with_stage(&case, &|body| {
                change_window_columns(body, &|column| {
                    let changed = Arc::new(change(&column.specification));
                    Some(window_column_with(column, changed, column.column.clone()))
                })
            });
            assert!(
                drifted.rendered.sql != case.artifact().rendered.sql || name == "false_interval",
                "{id} {name}"
            );
            assert!(issues(drifted).iter().any(|i| i == PLAN), "{id} {name}");
        }
    }
}

/// tests/test_sql_emission_verification.py::test_an_omitted_builder_threshold_check_is_refused
///
/// `monkeypatch.setattr(windowing, "range_arithmetic_problem", lambda *_: None)`: the
/// `forge-hooks` end-to-end form (the builder skips RANGE arithmetic; the walk does not).
#[test]
fn test_an_omitted_builder_threshold_check_is_refused() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_an_omitted_builder_threshold_check_is_refused",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        let _patch = patch::<
            fn(
                Option<&WindowFrameSpec>,
                &[(String, i128)],
                &[Arc<WindowOrderItem>],
            ) -> Option<(String, String)>,
        >("windowing.range_arithmetic_problem", |_, _, _| None);
        assert_plan_blocked(&build_case(&calls[0]), &id);
    }
}

/// tests/test_sql_emission_verification.py::test_serialized_offsets_and_thresholds_are_checked_data_only
///
/// Retired with its helpers (09:18Z harness-helper class): the forged value is the test-side
/// observation document of `_pietto_sql_emission_portable`, refused by the test-side
/// `_pietto_sql_emission_pure_boundary.parse_emission_observation`. The product half, the range
/// artifact it observes, builds and verifies here.
#[test]
fn test_serialized_offsets_and_thresholds_are_checked_data_only() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_serialized_offsets_and_thresholds_are_checked_data_only",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        let case = build_case(&calls[0]);
        assert!(emission_issues(case.artifact()).is_empty(), "{id}");
    }
}

// ---- G4: window result carriers. ----

/// `_with_window_result(artifact, function, change)`.
fn with_window_result(
    case: &Case,
    function: &str,
    change: &dyn Fn(&Realization) -> Realization,
) -> EmissionArtifactBase {
    with_stage(case, &|body| {
        change_window_columns(body, &|column| {
            if column.function != function {
                return None;
            }
            let image = &column.column;
            let realization = Arc::new(change(image.realization()));
            let image = Arc::new(graft!(image, realization = Some(realization)));
            Some(window_column_with(
                column,
                column.specification.clone(),
                image,
            ))
        })
    })
}

fn storage(kind: &str) -> Dict {
    Dict::from([("kind".to_owned(), text(kind))])
}

fn int_domain(low: &str, high: &str) -> Dict {
    Dict::from([
        ("kind".to_owned(), text("int_range")),
        ("min".to_owned(), text(low)),
        ("max".to_owned(), text(high)),
    ])
}

/// tests/test_sql_emission_verification.py::test_stale_or_false_window_result_claims_meet_the_independent_walk
#[test]
fn test_stale_or_false_window_result_claims_meet_the_independent_walk() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_stale_or_false_window_result_claims_meet_the_independent_walk",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        let target = targets(&id);
        let case = build_case(&calls[0]);
        let (small, medium, large) = if target == "postgres" {
            ("pg_int2", "pg_int4", "pg_int8")
        } else {
            ("my_smallint", "my_int", "my_bigint")
        };
        let low_kind = if target == "postgres" { small } else { medium };
        let mut unsigned = storage(low_kind);
        unsigned.insert("unsigned".into(), Value::Bool(true));
        let lag_wide = if target == "mysql" { medium } else { large };
        let mut changes: Vec<(&str, Box<RealizationChange>)> = vec![
            (
                "first_value",
                Box::new(move |r| graft!(r, storage = storage(large))),
            ),
            (
                "first_value",
                Box::new(move |r| graft!(r, storage = unsigned.clone())),
            ),
            (
                "lag",
                Box::new(move |r| graft!(r, storage = storage(small))),
            ),
            (
                "lag",
                Box::new(move |r| graft!(r, storage = storage(lag_wide))),
            ),
            (
                "lag",
                Box::new(|r| graft!(r, domain = int_domain("0", "99"))),
            ),
            (
                "lag",
                Box::new(|r| {
                    graft!(
                        r,
                        domain = int_domain(&I64_MIN.to_string(), &I64_MAX.to_string())
                    )
                }),
            ),
        ];
        if target == "mysql" {
            changes.push((
                "first_value",
                Box::new(move |r| graft!(r, storage = storage(small))),
            ));
        }
        for (index, (function, change)) in changes.iter().enumerate() {
            let drifted = with_window_result(&case, function, change.as_ref());
            assert!(
                issues(drifted).iter().any(|i| i == PLAN),
                "{id} {function} {index}"
            );
        }
    }
}

// ---- P: navigation defaults out of signed64, and MySQL carrier classes. ----

/// `_read(kind, 3, 7, **origin)` over a real read's origin objects: `origin` keeps the named
/// ones (`field`, `window`, `aggregate`, `literal`) of `base` and clears the others.
fn origin_read(base: &StageColumn, kind: &str, origin: &[&str]) -> StageColumn {
    let realization = Arc::new(Realization::new(
        "Int",
        storage(kind),
        BoolOrStr::Bool(true),
        int_domain("3", "7"),
        Some((3, 7)),
    ));
    let keep = |name: &str| origin.contains(&name);
    StageColumn {
        position: 0,
        name: "c0".into(),
        realization: Some(realization),
        field: base.field.clone().filter(|_| keep("field")),
        window: base.window.clone().filter(|_| keep("window")),
        aggregate: base.aggregate.clone().filter(|_| keep("aggregate")),
        literal: base.literal.clone().filter(|_| keep("literal")),
        ..base.clone()
    }
}

/// tests/test_sql_emission_verification.py::test_a_default_outside_signed64_is_refused_by_owner_and_walk
#[test]
fn test_a_default_outside_signed64_is_refused_by_owner_and_walk() {
    let real = real_order_item();
    assert!(real.read.field.is_some(), "a field read");
    let above = (i128::from(I64_MAX) + 1).to_string();
    let below = (i128::from(I64_MIN) - 1).to_string();
    for family in ["postgres", "mysql"] {
        for default in [above.as_str(), below.as_str()] {
            let kind = if family == "postgres" {
                "pg_int8"
            } else {
                "my_bigint"
            };
            let read = origin_read(&real.read, kind, &["field"]);
            let (produced, problem) = integer_value_result(family, &read, Some(default));
            assert!(produced.is_none(), "{family} {default}");
            assert_eq!(
                problem,
                Some((
                    "PIE-B1002".to_owned(),
                    "window_default_out_of_range".to_owned()
                )),
                "{family} {default}"
            );
            assert!(
                _window_integer_result(family, &read, Some(default)).is_err(),
                "{family} {default}"
            );
        }
    }
}

/// The origin objects of the recorded LITERAL, GROUPED and CARRIED width builds
/// (`_image_faults`' `literal_origin`, `aggregate_origin`, `window_origin`).
fn origin_columns() -> (StageColumn, StageColumn, StageColumn) {
    let calls = &cases(
        FIXTURE,
        FILE,
        "test_row_value_images_are_checked_before_inspection_and_serialization",
    )[0]
    .1;
    let find = |record: &Record, pick: &dyn Fn(&StageColumn) -> bool| {
        let case = build_case(record);
        for unit in units(case.query()) {
            let Unit::Row(body) = unit else { continue };
            for column in &body.columns {
                if let Some(image) = image_of(column)
                    && pick(&image)
                {
                    return (*image).clone();
                }
            }
        }
        panic!("no such origin")
    };
    (
        find(&calls[1], &|c| c.literal.is_some()),
        find(&calls[2], &|c| c.aggregate.is_some()),
        find(&calls[3], &|c| c.window.is_some()),
    )
}

/// A row column's retained image (`column.column`).
fn image_of(column: &RowColumn) -> Option<Arc<StageColumn>> {
    match column {
        RowColumn::Carry(c) => Some(c.column.clone()),
        RowColumn::Value(c) => Some(c.column.clone()),
        RowColumn::Window(c) => Some(c.column.clone()),
        _ => None,
    }
}

const ORIGIN_BLOCKED: (&str, &str) = ("PIE-B1002", "window_int_argument_not_admitted");

/// tests/test_sql_emission_verification.py::test_the_walk_refuses_an_unreviewed_mysql_carrier_class
///
/// Python passes `object()` as an origin; here each origin is a real one of a recorded build. An
/// aggregate origin of no grouped kind and a literal that is no `my_signed_int` anchor are the
/// classes `object()` stands for: a group-key origin with its kind forged, and the PostgreSQL
/// literal's own anchor.
#[test]
fn test_the_walk_refuses_an_unreviewed_mysql_carrier_class() {
    let real = real_order_item();
    let (literal, aggregate, window) = origin_columns();
    let grouped = aggregate.aggregate.as_ref().expect("an aggregate");
    let aggregate_other = AggregateOrigin {
        kind: "other".into(),
        aggregation: grouped.aggregation.clone(),
        result: grouped.result.clone(),
        inputs: grouped.inputs.clone(),
        key: grouped.key.clone(),
        aggregate: grouped.aggregate.clone(),
        function: grouped.function.clone(),
    };
    let with_aggregate = StageColumn {
        aggregate: Some(Arc::new(aggregate_other)),
        ..origin_read(&real.read, "my_int", &[])
    };
    let with_literal = StageColumn {
        literal: literal.literal.clone(),
        ..origin_read(&real.read, "my_int", &[])
    };
    let both = StageColumn {
        window: window.window.clone(),
        ..origin_read(&real.read, "my_int", &["field"])
    };
    let blocked = Some((ORIGIN_BLOCKED.0.to_owned(), ORIGIN_BLOCKED.1.to_owned()));
    for (name, read) in [
        ("aggregate", with_aggregate),
        ("literal", with_literal),
        ("field and window", both),
    ] {
        assert_eq!(
            integer_value_result("mysql", &read, None),
            (None, blocked.clone()),
            "{name}"
        );
        assert!(
            _window_integer_result("mysql", &read, None).is_err(),
            "{name}"
        );
    }
    // A value that the read relation computes, a VALUES column (the compiled query's field of
    // that storage) and a window over either stay a computed Int;
    // R2's profile keeps the refusal.
    let window_only = StageColumn {
        window: window.window.clone(),
        ..origin_read(&real.read, "my_signed_int", &[])
    };
    for (name, read) in [
        ("computed", origin_read(&real.read, "my_int", &[])),
        (
            "computed signed",
            origin_read(&real.read, "my_signed_int", &[]),
        ),
        (
            "values",
            origin_read(&real.read, "my_signed_int", &["field"]),
        ),
        ("window", window_only),
    ] {
        let expected = (storage("my_signed_int"), int_domain("3", "7"));
        assert_eq!(
            integer_value_result("mysql", &read, None),
            (Some(expected.clone()), None),
            "{name}"
        );
        assert_eq!(
            _window_integer_result("mysql", &read, None),
            Ok(expected),
            "{name}"
        );
        assert_eq!(
            closed(|| integer_value_result("mysql", &read, None)),
            (None, blocked.clone()),
            "{name}"
        );
    }
}

/// `_carrier_copy`: the pre-G7 producer, every value result copying its carrier verbatim.
fn carrier_copy(
    _family: &str,
    _function: &str,
    arguments: &[Arc<WindowArgument>],
    retained: &(String, BoolOrStr),
) -> (Option<Arc<Realization>>, Problem) {
    let read = (arguments.iter())
        .find_map(|item| item.read.clone())
        .expect("a read argument");
    let carrier = read.realization();
    let nullable = match &retained.1 {
        BoolOrStr::Bool(value) => *value,
        BoolOrStr::Str(value) => !value.is_empty(),
    };
    let copied = Realization::new(
        &carrier.tag,
        carrier.storage.clone(),
        BoolOrStr::Bool(nullable),
        carrier.domain.clone(),
        None,
    );
    (Some(Arc::new(copied)), None)
}

/// tests/test_sql_emission_verification.py::test_a_forged_mysql_bool_window_success_is_refused_everywhere
///
/// `monkeypatch.setattr(windowing, "result_realization", _carrier_copy)`: the `forge-hooks`
/// end-to-end form. The second half (the verifier's `_window_result_realization` faulted too,
/// a forged success refused by the test-side `decode_public`, portable observation and pure
/// boundary) checks test helpers only and retires with them (09:18Z harness-helper class).
#[test]
fn test_a_forged_mysql_bool_window_success_is_refused_everywhere() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_a_forged_mysql_bool_window_success_is_refused_everywhere",
    );
    assert_eq!(all.len(), 2);
    for (id, calls) in all {
        assert_eq!(calls.len(), 2, "{id}");
        let _patch = patch::<
            fn(
                &str,
                &str,
                &[Arc<WindowArgument>],
                &(String, BoolOrStr),
            ) -> (Option<Arc<Realization>>, Problem),
        >("windowing.result_realization", carrier_copy);
        let refused = build_case(&calls[0]);
        assert_plan_blocked(&refused, &id);
        assert_eq!(
            field(&document(&refused), "status"),
            &text("BLOCKED"),
            "{id}"
        );
    }
}

/// `body.columns[0]` of the last body and its image.
fn final_value_column(artifact: &EmissionArtifactBase) -> (Arc<RowBody>, RowColumn) {
    let query = row_query(&artifact.ast);
    let Some(Unit::Row(body)) = query.bodies.last() else {
        panic!("a final stage body")
    };
    (body.clone(), body.columns[0].clone())
}

/// `replace(column, column=image)` of a value column.
fn with_image(column: &RowColumn, image: StageColumn) -> RowColumn {
    match column {
        RowColumn::Value(c) => RowColumn::Value(Arc::new(graft!(c, column = Arc::new(image)))),
        RowColumn::Carry(c) => RowColumn::Carry(Arc::new(graft!(c, column = Arc::new(image)))),
        _ => panic!("a value or carried column"),
    }
}

/// tests/test_sql_emission_verification.py::test_row_value_images_are_checked_before_inspection_and_serialization
///
/// The test-side `decode_public`, portable observation and pure boundary consumers retire with
/// their helpers (09:18Z harness-helper class); the crate's own consumers are all checked: the
/// row verifier, the emission check, inspection, and the constructor fault through the build.
#[test]
fn test_row_value_images_are_checked_before_inspection_and_serialization() {
    let calls = &cases(
        FIXTURE,
        FILE,
        "test_row_value_images_are_checked_before_inspection_and_serialization",
    )[0]
    .1;
    assert_eq!(calls.len(), 5);
    let case = build_case(&calls[0]);
    let artifact = case.artifact();
    assert!(emission_issues(artifact).is_empty());
    let (body, column) = final_value_column(artifact);
    let image = image_of(&column).expect("an image");
    let query = row_query(&artifact.ast);
    let Unit::Row(first) = &query.bodies[0] else {
        panic!("a first stage body")
    };
    let first_image = image_of(&first.columns[0]).expect("a first image");
    let Scan::Source(scan) = &first.scan else {
        panic!("a source scan")
    };
    let (literal, aggregate, window) = origin_columns();
    let faults: Vec<(&str, StageColumn)> = vec![
        (
            "position",
            StageColumn {
                position: 99,
                ..(*image).clone()
            },
        ),
        (
            "name",
            StageColumn {
                name: "foreign".into(),
                ..(*image).clone()
            },
        ),
        (
            "terminal",
            StageColumn {
                terminal: first_image.terminal.clone(),
                ..(*image).clone()
            },
        ),
        (
            "realization",
            StageColumn {
                realization: Some(Arc::new(graft!(
                    image.realization(),
                    storage = storage("pg_int2")
                ))),
                ..(*image).clone()
            },
        ),
        (
            "field",
            StageColumn {
                field: Some(artifact.request.sources[0].fields[0].clone()),
                ..(*image).clone()
            },
        ),
        (
            "source_port",
            StageColumn {
                source_port: first_image.source_port.clone(),
                ..(*image).clone()
            },
        ),
        (
            "literal",
            StageColumn {
                literal: literal.literal.clone(),
                ..(*image).clone()
            },
        ),
        (
            "aggregate",
            StageColumn {
                aggregate: aggregate.aggregate.clone(),
                ..(*image).clone()
            },
        ),
        (
            "window",
            StageColumn {
                window: window.window.clone(),
                ..(*image).clone()
            },
        ),
        (
            "scope",
            StageColumn {
                scope: Some(scan.symbol.clone()),
                ..(*image).clone()
            },
        ),
    ];
    for (name, forged_image) in faults {
        let changed = with_image(&column, forged_image);
        let mut bodies = query.bodies.clone();
        *bodies.last_mut().expect("a body") =
            Unit::Row(Arc::new(graft!(body, columns = vec![changed])));
        let ast = Query::SQLRowQuery(Arc::new(SQLRowQuery {
            request: query.request.clone(),
            bodies,
            nodes: query.nodes,
            written: Default::default(),
        }));
        let forged = artifact_with(artifact, None, Some(ast.clone()));
        assert!(
            !verify_row_query(&case.ast, &artifact.request, &ast, None),
            "{name}"
        );
        assert!(
            issues(artifact_with(&forged, None, None))
                .iter()
                .any(|i| i == PLAN),
            "{name}"
        );
        let forged: Arc<dyn EmissionArtifact> = Arc::new(forged);
        let inspected = inspect_project_sql_emission(
            &InspectionArtifact::Project(forged),
            &InspectionRequest::Project(artifact.request.clone()),
            &ProjectOnly,
        );
        let Err(error) = inspected else {
            panic!("{name}: inspected")
        };
        assert!(error.contains("verified artifact"), "{name}: {error}");
    }
    // A producer image and every downstream read coordinated by a constructor fault.
    let _patch = patch::<
        fn(
            &pietto_ast::ast_nodes::Ast,
            &RowValue,
            i64,
            &str,
            &pietto_emit::_project::project_sql_emission_results::PortObject,
            &pietto_emit::_project::project_sql_emission_results::PortObject,
            &str,
        ) -> Arc<StageColumn>,
    >(
        "sql_ast._value_column_image",
        |ast, value, position, label, export, terminal, family| {
            let image = pietto_emit::_project::project_sql_emission_ast::_value_column_image(
                ast, value, position, label, export, terminal, family,
            );
            if !matches!(value, RowValue::SQLOperation(_)) {
                return image;
            }
            let realization = Arc::new(graft!(image.realization(), storage = storage("pg_int2")));
            Arc::new(graft!(image, realization = Some(realization)))
        },
    );
    let refused = build_case(&calls[4]);
    assert_plan_blocked(&refused, "constructor fault");
    let public = document(&refused);
    assert_eq!(field(&public, "status"), &text("BLOCKED"));
    let Value::Object(pairs) = &public else {
        panic!("a document")
    };
    assert!(!pairs.iter().any(|(key, _)| *key == Key::Str("sql".into())));
}

/// A project-only inspection (no compiled artifact reaches it).
struct ProjectOnly;
impl pietto_emit::ports::CompiledEmissionCheck for ProjectOnly {
    fn verify_compiled_emission(
        &self,
        _: &Arc<pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase>,
        _: &Arc<pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission>,
    ) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError> {
        unreachable!("a project inspection")
    }
}

/// tests/test_sql_emission_verification.py::test_restored_carrier_width_forgeries_fail_independent_consumers
///
/// The public-document and observation halves are refused by test-side decoders (09:18Z
/// harness-helper class); the crate's row verifier refuses the forged width here.
#[test]
fn test_restored_carrier_width_forgeries_fail_independent_consumers() {
    let all = cases(
        FIXTURE,
        FILE,
        "test_restored_carrier_width_forgeries_fail_independent_consumers",
    );
    assert_eq!(all.len(), 4);
    for (id, calls) in all {
        let target = targets(&id);
        let literal = param(&id, &["body0", "body1"]) == "body0";
        let case = build_case(&calls[0]);
        assert_eq!(case.outcome.status, "VERIFIED", "{id}");
        let function = if literal { "lag" } else { "first_value" };
        let stale = match (target, literal) {
            ("postgres", _) => "pg_int4",
            (_, true) => "my_int",
            _ => "my_smallint",
        };
        let forged = with_window_result(&case, function, &|r| graft!(r, storage = storage(stale)));
        assert!(
            !verify_row_query(&case.ast, &case.artifact().request, &forged.ast, None),
            "{id}"
        );
    }
}
