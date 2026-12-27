//! Forged-input ports of lane l5fx-plan (`stage2/lanes/L5-FORGE-INDEX.md` §4) that need an
//! emission: the emission halves of `tests/test_sql_query_parameters.py`'s verifier forgeries (the
//! plan halves are `pietto-plan/tests/forge_l5fx_plan/test_sql_query_parameters.rs`). Sources and
//! contracts are the oracle's (`stage2/prep/l5fx-plan/dump_param_sources.py` and
//! `dump_param_contracts.py`, 0.2.3).
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission::{
    EmissionArtifact, EmissionArtifactBase, emit_project_sql,
};
use pietto_emit::_project::project_sql_emission_ast::{
    GeneratedRequirement, OriginalRequirement, RowBody, RowColumn, RowStageUse, SQLRowQuery, Scan,
    Subject, Unit, ValueRoot, row_value_roots, statement_units,
};
use pietto_emit::_project::project_sql_emission_rendering::{RenderedSQL, render_row_sql};
use pietto_emit::_project::project_sql_emission_rows::{Realization, SQLParameterRead};
use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
use pietto_emit::_project::project_sql_emission_windows::{
    WindowArgument, WindowColumn, WindowStage,
};
use pietto_emit::py::{SQLRowQueryOrCompiledSQLQuery, SQLSelectOrSQLRowQueryOrSQLJoinQuery};
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pyvalue::json::Value;

const SHAPE: &str = "shape Row:\n    id: Int\n    flag: Bool | None\n    text: Text\n    money: Decimal(9, 2)\n    ratio: Float\n    id_key = unique(id)\n";
const REUSE: &str = "query result(low: Int, flag2: Bool | None):\n    from rows\n    let next = low + 1\n    where id > low and id != 7 and id >= low and flag2 is None\n    select:\n        display_text = text\n        again = low\n";
const WINDOWS: &str = "query result(k: Int, d: Int, v: Int):\n    from rows\n    select:\n        id\n        a = lag(id, k, d) window(order by id)\n        b = ntile(k) window(order by id)\n        c = nth_value(id, k) window(order by id rows between unbounded preceding and unbounded following)\n        e = lag(v) window(order by id)\n";
const LET_BIND: &str = "shape Row:\n    id: Int\n    decoy: Int\n    plain: Int\n    neighbor: Int | None\nsource rows: Row = postgres.table(\"opaque\")\nquery result(low: Int, label: Text | None):\n    let kept:\n        from rows\n        where id > low and plain != 3\n        select:\n            id\n            echo = label\n            above = low + 1\n    from kept\n    where id > low\n    select:\n        id\n        echo\n        above\n";

/// `probe.parameterized_fixture(target, body)["source"]`.
fn parameterized(target: &str, body: &str) -> String {
    format!("{SHAPE}source rows: Row = {target}.table(\"opaque.locator.not.sql\")\n{body}")
}

/// `probe.build_case(directory, source, contract, policy)`: the verified plan's emission
/// artifact, which must be `VERIFIED`.
fn case(
    name: &str,
    source: &str,
    contract: &[u8],
    policy: ProjectSQLLiteralPolicy,
) -> Arc<dyn EmissionArtifact> {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge_l5fx_plan_{}_{name}_{call}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("dir");
    let config = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";
    std::fs::write(root.join("pietto.toml"), config).expect("config");
    std::fs::write(root.join("main.pietto"), source).expect("source");
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(&mut ast, &StrOrPath::Path(root), None, &BTreeSet::new());
    assert!(parsed.ok(), "{name}: {:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("{name}: not concrete")
    };
    let ir = build_project_query_block_ir(&completed, &ast).expect("ir");
    let verification = verify_project_query_block_ir(&ir, &ast).expect("verified ir");
    let bundle = build_project_query_block_ir_analysis_bundle(&verification).expect("bundle");
    let selected = (ir.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("result");
    let plan = build_project_sql_plan(&ast, &completed, &bundle, selected, policy).expect("plan");
    let checked = verify_project_sql_plan(&ast, &plan, &completed, &bundle, selected, policy, None)
        .expect("plan verification");
    assert!(checked.verified(), "{name}: {:?}", checked.issues);
    let outcome = emit_project_sql(&Arc::new(ast), &checked, contract, None, None);
    assert_eq!(outcome.status, "VERIFIED", "{name}: {:?}", outcome.blockers);
    outcome.artifact.clone().expect("artifact")
}

/// `dataclasses.replace(artifact, ...)` of the base class: the same field values in a new
/// artifact (requirements are copied field by field; the control asserts the copy verifies).
fn copied(artifact: &EmissionArtifactBase) -> EmissionArtifactBase {
    EmissionArtifactBase {
        arena: artifact.arena.clone(),
        request: artifact.request.clone(),
        ast: artifact.ast.clone(),
        rendered: artifact.rendered.clone(),
        original_requirements: (artifact.original_requirements.iter())
            .map(|r| OriginalRequirement {
                entry: r.entry.clone(),
                rule: r.rule.clone(),
            })
            .collect(),
        generated_requirements: (artifact.generated_requirements.iter())
            .map(|r| GeneratedRequirement {
                kind: r.kind.clone(),
                subject: r.subject.clone(),
                rule: r.rule.clone(),
                premises: r.premises.clone(),
                evidence: r.evidence.clone(),
            })
            .collect(),
        fixed_values: artifact.fixed_values.clone(),
        parameter_uses: artifact.parameter_uses.clone(),
        proven: Default::default(),
    }
}

fn issues(artifact: EmissionArtifactBase) -> Vec<String> {
    let request = artifact.request.clone();
    let artifact: Arc<dyn EmissionArtifact> = Arc::new(artifact);
    verify_project_sql_emission(&artifact, &request).issues
}

fn verified(artifact: EmissionArtifactBase) -> bool {
    issues(artifact).is_empty()
}

/// The copy verifies; reversed `parameter_uses` do not.
fn assert_uses_reorder_refused(artifact: &Arc<dyn EmissionArtifact>) {
    let base = artifact.base().expect("base artifact");
    assert!(verified(copied(base)), "control");
    let mut reordered = copied(base);
    reordered.parameter_uses.reverse();
    assert!(!verified(reordered));
}

/// Python's `object.__setattr__(leaf, "realization", realization)` on one window argument's
/// parameter leaf, as a rebuild of the leaf's holders: its argument, its column (held by both
/// `body.columns` and the body's window stage), the stage and the body, then every later body
/// whose stage scan reads a rebuilt body; the rest of the query stays shared. The artifact keeps
/// its SQL bytes and takes the rebuilt query's events, as Python's rendering sees the mutated
/// leaf (asserted: the bytes are unchanged), and its generated requirements name the rebuilt
/// bodies and query.
fn with_leaf_realization(
    base: &EmissionArtifactBase,
    leaf: &Arc<SQLParameterRead>,
    realization: Arc<Realization>,
) -> EmissionArtifactBase {
    let SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLRowQuery(query) = &base.ast else {
        panic!("not a row query")
    };
    let read = Arc::new(SQLParameterRead {
        original: leaf.original.clone(),
        r#use: leaf.r#use.clone(),
        physical_type: leaf.physical_type.clone(),
        realization,
    });
    let mut columns: HashMap<*const WindowColumn, Arc<WindowColumn>> = HashMap::new();
    let mut column = |c: &Arc<WindowColumn>| -> Arc<WindowColumn> {
        let holds =
            |a: &Arc<WindowArgument>| a.parameter.as_ref().is_some_and(|p| Arc::ptr_eq(p, leaf));
        if !c.arguments.iter().any(holds) {
            return c.clone();
        }
        let arguments = (c.arguments.iter())
            .map(|a| {
                if !holds(a) {
                    return a.clone();
                }
                Arc::new(WindowArgument {
                    position: a.position,
                    role: a.role.clone(),
                    read: a.read.clone(),
                    literal: a.literal.clone(),
                    parameter: Some(read.clone()),
                })
            })
            .collect();
        (columns.entry(Arc::as_ptr(c)))
            .or_insert_with(|| {
                Arc::new(WindowColumn {
                    or_zero: c.or_zero,
                    ordinal: c.ordinal,
                    export: c.export.clone(),
                    window: c.window.clone(),
                    function: c.function.clone(),
                    arguments,
                    specification: c.specification.clone(),
                    inputs: c.inputs.clone(),
                    symbol: c.symbol.clone(),
                    label: c.label.clone(),
                    column: c.column.clone(),
                    selected: c.selected,
                    argument_cast: c.argument_cast.clone(),
                    result_cast: c.result_cast.clone(),
                    guard: c.guard.clone(),
                })
            })
            .clone()
    };
    let mut bodies: HashMap<*const RowBody, Arc<RowBody>> = HashMap::new();
    let mut units = Vec::new();
    for unit in &query.bodies {
        let Unit::Row(body) = unit else {
            // shortcut: only stage scans are followed; WINDOWS' query has no other reader.
            units.push(unit.clone());
            continue;
        };
        let window = body.window.as_ref().map(|stage| {
            let rebuilt: Vec<_> = stage.columns.iter().map(&mut column).collect();
            if rebuilt
                .iter()
                .zip(&stage.columns)
                .all(|(a, b)| Arc::ptr_eq(a, b))
            {
                return stage.clone();
            }
            Arc::new(WindowStage {
                r#ref: stage.r#ref.clone(),
                definitions: stage.definitions.clone(),
                columns: rebuilt,
            })
        });
        let body_columns: Vec<RowColumn> = (body.columns.iter())
            .map(|c| match c {
                RowColumn::Window(w) => RowColumn::Window(column(w)),
                other => other.clone(),
            })
            .collect();
        let scan = match &body.scan {
            Scan::Stage(scan) => match bodies.get(&Arc::as_ptr(&scan.body)) {
                Some(rebuilt) => Scan::Stage(Arc::new(RowStageUse {
                    body: rebuilt.clone(),
                    block: scan.block.clone(),
                    symbol: scan.symbol.clone(),
                })),
                None => body.scan.clone(),
            },
            other => other.clone(),
        };
        let same_window = match (&window, &body.window) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => true,
        };
        if same_window && scan == body.scan {
            units.push(unit.clone());
            continue;
        }
        let rebuilt = Arc::new(RowBody {
            definition: body.definition.clone(),
            block: body.block.clone(),
            index: body.index,
            scan,
            columns: body_columns,
            terminals: body.terminals.clone(),
            predicate: body.predicate.clone(),
            r#final: body.r#final,
            symbol: body.symbol.clone(),
            cte_columns: body.cte_columns.clone(),
            aggregation: body.aggregation.clone(),
            window,
            laterals: body.laterals.clone(),
            apart: body.apart,
        });
        bodies.insert(Arc::as_ptr(body), rebuilt.clone());
        units.push(Unit::Row(rebuilt));
    }
    assert!(!columns.is_empty(), "the leaf is no window argument's");
    let query = Arc::new(SQLRowQuery {
        request: query.request.clone(),
        bodies: units,
        nodes: query.nodes,
        written: Default::default(),
    });
    let mut forged = copied(base);
    // A requirement names the unit that the statement writes.
    let forged_query = SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLRowQuery(query.clone());
    let before = statement_units(&base.arena, &base.ast);
    let after = statement_units(&base.arena, &forged_query);
    for requirement in &mut forged.generated_requirements {
        match &requirement.subject {
            Subject::Unit(unit) => {
                if let Some(at) = before.iter().position(|written| written == unit) {
                    requirement.subject = Subject::Unit(after[at].clone());
                }
            }
            Subject::Query(old) if *old == base.ast => {
                requirement.subject = Subject::Query(
                    SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLRowQuery(query.clone()),
                );
            }
            _ => {}
        }
    }
    let again = render_row_sql(
        &base.arena,
        &SQLRowQueryOrCompiledSQLQuery::SQLRowQuery(query.clone()),
    )
    .expect("rendering");
    assert_eq!(
        again.sql, base.rendered.sql,
        "the forged leaf changed the bytes"
    );
    forged.ast = SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLRowQuery(query);
    forged.rendered = again;
    forged
}

/// tests/test_sql_query_parameters.py::test_verifiers_reject_a_forged_parameter_image
///
/// The emission half: `replace(artifact, parameter_uses=artifact.parameter_uses[::-1])`.
#[test]
fn test_verifiers_reject_a_forged_parameter_image() {
    let contract = include_bytes!("fixtures/forge_l5fx_plan/reuse_postgres.contract.json");
    let source = parameterized("postgres", REUSE);
    let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
    assert_uses_reorder_refused(&case("param_image", &source, contract, policy));
}

/// tests/test_sql_query_parameters.py::test_the_plan_verifier_rederives_a_read_inside_a_let
///
/// The emission half: the verifier re-reads every stage's occurrence order.
#[test]
fn test_the_plan_verifier_rederives_a_read_inside_a_let() {
    let contract = include_bytes!("fixtures/forge_l5fx_plan/let_bind_postgres.contract.json");
    let policy = ProjectSQLLiteralPolicy::BindSafeLiterals;
    assert_uses_reorder_refused(&case("let_read", LET_BIND, contract, policy));
}

/// tests/test_sql_query_parameters.py::test_verifiers_reject_forged_window_parameters
///
/// The emission half's renderings, per target: the AST rendered again verifies; the rendering
/// with no count roles (`patch.setattr(windowing, "COUNT_ROLES", frozenset())`, an inject stub:
/// its bytes are the oracle's) is refused, since the verifier re-derives the count tokens.
#[test]
fn test_verifiers_reject_forged_window_parameters() {
    let fixtures: [(&str, &[u8], &[u8], &str); 2] = [
        (
            "postgres",
            include_bytes!("fixtures/forge_l5fx_plan/windows_postgres.contract.json"),
            include_bytes!("fixtures/forge_l5fx_plan/windows_postgres.forged.sql"),
            "LAG(\"s0\".\"order.id\", CAST($1 AS pg_catalog.int8), CAST($2",
        ),
        (
            "mysql",
            include_bytes!("fixtures/forge_l5fx_plan/windows_mysql.contract.json"),
            include_bytes!("fixtures/forge_l5fx_plan/windows_mysql.forged.sql"),
            "LAG(`s0`.`order.id`, CAST(? AS SIGNED), CAST(? AS SIGNED))",
        ),
    ];
    for (target, contract, forged_sql, forged_count) in fixtures {
        let source = parameterized(target, WINDOWS);
        let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
        let artifact = case("window_params", &source, contract, policy);
        let base = artifact.base().expect("base artifact");
        let SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLRowQuery(query) = &base.ast else {
            panic!("{target}: not a row query")
        };
        let query = SQLRowQueryOrCompiledSQLQuery::SQLRowQuery(query.clone());
        let again = render_row_sql(&base.arena, &query).expect("rendering");
        let mut rendered = copied(base);
        rendered.rendered = again.clone();
        assert!(verified(rendered), "{target}: rendered again");

        let text = std::str::from_utf8(forged_sql).expect("UTF-8");
        assert!(text.contains(forged_count), "{target}");
        let mut forged = copied(base);
        forged.rendered = Arc::new(RenderedSQL {
            ast: again.ast.clone(),
            sql: forged_sql.to_vec(),
            events: again.events.clone(),
            expression_ranges: again.expression_ranges.clone(),
        });
        assert!(!verified(forged), "{target}: forged count");
        assert!(verified(copied(base)), "{target}: unchanged");

        // Each parameter leaf claiming another valid-looking realization.
        let SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLRowQuery(query) = &base.ast else {
            unreachable!()
        };
        let leaves: HashMap<String, Arc<SQLParameterRead>> = (row_value_roots(&query.bodies)
            .iter())
        .filter_map(|root| match root {
            ValueRoot::Window(argument) => (argument.parameter.as_ref())
                .map(|parameter| (argument.role.clone(), parameter.clone())),
            ValueRoot::Value(_) | ValueRoot::Again(_) => None,
        })
        .collect();
        let with_domain = |r: &Realization, bounds: &[(&str, &str)], proven| {
            let mut domain = r.domain.clone();
            for (key, value) in bounds {
                domain.insert((*key).to_owned(), Value::Str((*value).into()));
            }
            Arc::new(Realization {
                tag: r.tag.clone(),
                storage: r.storage.clone(),
                nullable: r.nullable.clone(),
                domain,
                proven_int_range: proven,
                binding: r.binding,
                varies: r.varies,
                absent: r.absent,
                obligation: r.obligation.clone(),
                proven_most: None,
                origins: std::collections::BTreeSet::new(),
            })
        };
        let (offset, value) = (&leaves["offset"].realization, &leaves["value"].realization);
        for (role, realization) in [
            (
                "offset",
                with_domain(offset, &[("min", "-1")], offset.proven_int_range),
            ),
            ("default", leaves["bucket"].realization.clone()),
            (
                "value",
                with_domain(value, &[("min", "0"), ("max", "100")], Some((0, 100))),
            ),
        ] {
            let leaf = &leaves[role];
            let control = with_leaf_realization(base, leaf, leaf.realization.clone());
            assert_eq!(
                issues(control),
                [""; 0],
                "{target}: {role} rebuilt unchanged"
            );
            let forged = with_leaf_realization(base, leaf, realization);
            assert!(!verified(forged), "{target}: {role}");
        }
        assert!(verified(copied(base)), "{target}: restored");
    }
}
