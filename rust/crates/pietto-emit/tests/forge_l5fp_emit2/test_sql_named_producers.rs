//! `tests/test_sql_named_producers.py`: the named-chain layout and the complete artifact forged
//! against the original inventory (`M_named_chain`, `table_bag`, both targets).

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{
    EmissionArtifact, EmissionArtifactBase, EmissionOutcome, serialize_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_ast::{
    GeneratedRequirement, SQLCTE, SQLColumn, SQLNamedUse, SQLScan, SQLSelect, SQLSymbol,
};
use pietto_emit::_project::project_sql_emission_contract::PreparedEmission;
use pietto_emit::_project::project_sql_emission_rendering::{RenderedSQL, RenderingEvent};
use pietto_emit::_project::project_sql_emission_scopes::{
    EmissionLayout, ScopeDefinition, ScopeUse, TerminalBinding, verify_emission_layout,
};
use pietto_emit::_project::project_sql_emission_verification::verify_project_sql_emission;
use pietto_emit::py::{SQLColumnOrSQLLiteralColumn as Column, SQLScanOrSQLNamedUse};
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

use crate::forge::{Case, Record, artifact_with, build_case, records};

const FILE: &str = "test_sql_named_producers";

/// The module fixture `built(target)`: the recorded `M_named_chain`/`table_bag` build of
/// `target` (whichever node of the file's xdist worker built it first).
fn built(target: &str) -> Case {
    let connector = format!("{target}.table");
    let record: Record = (records(crate::forge_l5fp_emit2::FIXTURE).into_iter())
        .find(|record| {
            record.test.contains(FILE)
                && record.files.values().any(|body| body.contains(&connector))
        })
        .expect("a recorded named chain");
    build_case(&record)
}

fn layout_with(
    layout: &EmissionLayout,
    definitions: Vec<Arc<ScopeDefinition>>,
    uses: Vec<Arc<ScopeUse>>,
) -> EmissionLayout {
    EmissionLayout {
        verification: layout.verification.clone(),
        definitions,
        uses,
    }
}

fn binding_with(
    link: &TerminalBinding,
    terminal: Option<pietto_emit::_project::project_sql_emission_scopes::Terminal>,
    input_port: Option<pietto_emit::_project::project_sql_emission_scopes::PortOrCompiled>,
) -> Arc<TerminalBinding> {
    Arc::new(TerminalBinding {
        canonical: link.canonical.clone(),
        terminal: terminal.unwrap_or_else(|| link.terminal.clone()),
        input_port: input_port.unwrap_or_else(|| link.input_port.clone()),
    })
}

fn use_with(
    scope_use: &ScopeUse,
    bindings: Vec<Arc<TerminalBinding>>,
    producer: Option<Arc<ScopeDefinition>>,
) -> Arc<ScopeUse> {
    Arc::new(ScopeUse {
        original: scope_use.original.clone(),
        producer: producer.unwrap_or_else(|| scope_use.producer.clone()),
        consumer: scope_use.consumer.clone(),
        bindings,
    })
}

/// tests/test_sql_named_producers.py::test_layout_corruptions_fail_against_original_inventory
#[test]
fn test_layout_corruptions_fail_against_original_inventory() {
    let (case, foreign_case) = (built("postgres"), built("mysql"));
    let (artifact, foreign) = (case.artifact(), foreign_case.artifact());
    let layout = &artifact.request.layout;
    assert!(
        verify_emission_layout(&case.ast, layout, &case.checked),
        "the original layout"
    );
    let last = layout.uses.last().expect("a use");
    let link = &last.bindings[0];
    let with_last = |changed: Arc<ScopeUse>| {
        let mut uses = layout.uses.clone();
        *uses.last_mut().unwrap() = changed;
        layout_with(layout, layout.definitions.clone(), uses)
    };
    for mutation in [
        "missing_definition",
        "missing_terminal",
        "collapsed_use",
        "wrong_terminal",
        "foreign_port",
        "cycle",
    ] {
        let changed = match mutation {
            "missing_definition" => layout_with(
                layout,
                layout.definitions[1..].to_vec(),
                layout.uses.clone(),
            ),
            "missing_terminal" => {
                let second = &layout.definitions[1];
                let mut definitions = layout.definitions.clone();
                definitions[1] = Arc::new(ScopeDefinition {
                    original: second.original.clone(),
                    terminals: second.terminals[..second.terminals.len() - 1].to_vec(),
                });
                layout_with(layout, definitions, layout.uses.clone())
            }
            "collapsed_use" => layout_with(
                layout,
                layout.definitions.clone(),
                layout.uses[..layout.uses.len() - 1].to_vec(),
            ),
            "wrong_terminal" => {
                let terminal = layout.definitions[0].terminals[0].clone();
                let mut bindings = last.bindings.clone();
                bindings[0] = binding_with(link, Some(terminal), None);
                with_last(use_with(last, bindings, None))
            }
            "foreign_port" => {
                let port = (foreign.request.layout.uses.last().unwrap().bindings[0])
                    .input_port
                    .clone();
                let mut bindings = last.bindings.clone();
                bindings[0] = binding_with(link, None, Some(port));
                with_last(use_with(last, bindings, None))
            }
            _ => with_last(use_with(
                last,
                last.bindings.clone(),
                Some(last.consumer.clone()),
            )),
        };
        assert!(
            !verify_emission_layout(&case.ast, &changed, &case.checked),
            "{mutation}"
        );
    }
}

fn select(artifact: &EmissionArtifactBase) -> Arc<SQLSelect> {
    match &artifact.ast {
        pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLSelect(select) => select.clone(),
        _ => panic!("a named chain renders one SELECT"),
    }
}

fn select_with(
    ast: &SQLSelect,
    scan: Option<SQLScanOrSQLNamedUse>,
    columns: Option<Vec<Column>>,
    ctes: Option<Vec<Arc<SQLCTE>>>,
) -> Arc<SQLSelect> {
    Arc::new(SQLSelect {
        request: ast.request.clone(),
        scan: scan.unwrap_or_else(|| ast.scan.clone()),
        columns: columns.unwrap_or_else(|| ast.columns.clone()),
        definition: ast.definition.clone(),
        ctes: ctes.unwrap_or_else(|| ast.ctes.clone()),
        written: Default::default(),
    })
}

fn sql_column(column: &Column) -> &Arc<SQLColumn> {
    match column {
        Column::SQLColumn(column) => column,
        Column::SQLLiteralColumn(_) => panic!("a field column"),
    }
}

/// `replace(column, producer=..., source_field=...)`.
fn column_with(
    column: &SQLColumn,
    producer: Option<Arc<TerminalBinding>>,
    source_field: Option<Arc<pietto_emit::_project::project_sql_emission_contract::BoundField>>,
) -> Column {
    Column::SQLColumn(Arc::new(SQLColumn {
        ordinal: column.ordinal,
        scan: column.scan.clone(),
        source_field: source_field.unwrap_or_else(|| column.source_field.clone()),
        source_port: column.source_port.clone(),
        input_port: column.input_port.clone(),
        export: column.export.clone(),
        projection: column.projection.clone(),
        symbol: column.symbol.clone(),
        label: column.label.clone(),
        producer: producer.unwrap_or_else(|| column.producer.clone()),
        origin: column.origin.clone(),
    }))
}

/// `graft(request, normalized_bytes=...)`.
fn request_with_bytes(
    request: &PreparedEmission,
    normalized_bytes: Vec<u8>,
) -> Arc<PreparedEmission> {
    Arc::new(PreparedEmission {
        arena: request.arena.clone(),
        verification: request.verification.clone(),
        accepted_bytes: request.accepted_bytes.clone(),
        normalized_bytes,
        family: request.family.clone(),
        release: request.release.clone(),
        sources: request.sources.clone(),
        premises: request.premises.clone(),
        target_request: request.target_request.clone(),
        report: request.report.clone(),
        source_map: request.source_map.clone(),
        assessment: request.assessment.clone(),
        layout: request.layout.clone(),
        input_blockers: request.input_blockers.clone(),
        scalar_meaning: request.scalar_meaning.clone(),
        rewrite: request.rewrite.clone(),
        early: request.early,
        proven: Default::default(),
    })
}

fn replace_bytes(haystack: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let text = std::str::from_utf8(haystack).expect("UTF-8");
    let (from, to) = (
        std::str::from_utf8(from).unwrap(),
        std::str::from_utf8(to).unwrap(),
    );
    assert!(text.contains(from), "{from:?} not in the bytes");
    text.replace(from, to).into_bytes()
}

/// tests/test_sql_named_producers.py::test_complete_artifact_rejects_coherent_and_local_grafts
#[test]
fn test_complete_artifact_rejects_coherent_and_local_grafts() {
    let case = built("postgres");
    let artifact = case.artifact();
    let ast = select(artifact);
    let original: Arc<dyn EmissionArtifact> = case.outcome.artifact.clone().unwrap();
    assert!(
        verify_project_sql_emission(&original, &artifact.request)
            .issues
            .is_empty()
    );
    for mutation in [
        "immediate_port",
        "representation",
        "reversed_ctes",
        "missing_cte",
        "capture",
        "bytes",
        "unicode_range",
        "requirements",
        "premise",
        "root",
        "contract",
    ] {
        let mut changed = artifact_with(artifact, None, None);
        let over = |query: Arc<SQLSelect>| {
            Some(pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLSelect(query))
        };
        match mutation {
            "immediate_port" | "representation" => {
                let first = sql_column(&ast.columns[0]);
                let column = if mutation == "immediate_port" {
                    let cte_first = sql_column(&ast.ctes[0].body.columns[0]);
                    column_with(first, Some(cte_first.producer.clone()), None)
                } else {
                    let second = sql_column(&ast.columns[1]);
                    column_with(first, None, Some(second.source_field.clone()))
                };
                let columns = [vec![column], ast.columns[1..].to_vec()].concat();
                changed = artifact_with(
                    artifact,
                    None,
                    over(select_with(&ast, None, Some(columns), None)),
                );
            }
            "reversed_ctes" => {
                let ctes = ast.ctes.iter().rev().cloned().collect();
                changed = artifact_with(
                    artifact,
                    None,
                    over(select_with(&ast, None, None, Some(ctes))),
                );
            }
            "missing_cte" => {
                changed = artifact_with(
                    artifact,
                    None,
                    over(select_with(&ast, None, None, Some(ast.ctes[1..].to_vec()))),
                );
                changed.generated_requirements.drain(..8);
            }
            "capture" => {
                // `replace(ast.scan, symbol=replace(ast.scan.symbol, name="p0"))`: the final
                // SELECT reads its CTE through a named use.
                let symbol_with = |symbol: &SQLSymbol| {
                    Arc::new(SQLSymbol {
                        position: symbol.position,
                        binding: symbol.binding.clone(),
                        name: "p0".into(),
                    })
                };
                let scan = match &ast.scan {
                    SQLScanOrSQLNamedUse::SQLNamedUse(named) => {
                        SQLScanOrSQLNamedUse::SQLNamedUse(Arc::new(SQLNamedUse {
                            cte: named.cte.clone(),
                            r#use: named.r#use.clone(),
                            symbol: symbol_with(&named.symbol),
                            binding: named.binding.clone(),
                        }))
                    }
                    SQLScanOrSQLNamedUse::SQLScan(scan) => {
                        SQLScanOrSQLNamedUse::SQLScan(Arc::new(SQLScan {
                            source: scan.source.clone(),
                            realization: scan.realization.clone(),
                            r#use: scan.r#use.clone(),
                            symbol: symbol_with(&scan.symbol),
                            binding: scan.binding.clone(),
                        }))
                    }
                };
                changed = artifact_with(
                    artifact,
                    None,
                    over(select_with(&ast, Some(scan), None, None)),
                );
            }
            "bytes" => {
                let sql = replace_bytes(&artifact.rendered.sql, b"FROM \"p0\"", b"FROM \"p1\"");
                changed = artifact_with(
                    artifact,
                    Some(rendered_with(&artifact.rendered, sql, None)),
                    None,
                );
            }
            "unicode_range" => {
                let sql = &artifact.rendered.sql;
                let index = (artifact.rendered.events.iter())
                    .position(|e| {
                        sql[e.start as usize..e.end as usize]
                            .windows(2)
                            .any(|w| w == b"\xc3\xa9")
                    })
                    .expect("an event over the e-acute");
                let mut events = artifact.rendered.events.clone();
                let event = &events[index];
                events[index] = Arc::new(RenderingEvent {
                    kind: event.kind.clone(),
                    role: event.role.clone(),
                    subject: event.subject.clone(),
                    start: event.start,
                    end: event.end - 1,
                    origins: event.origins.clone(),
                });
                let rendered = rendered_with(&artifact.rendered, sql.clone(), Some(events));
                changed = artifact_with(artifact, Some(rendered), None);
            }
            "requirements" => {
                changed.original_requirements.clear();
                changed.generated_requirements.clear();
            }
            "premise" => {
                let first = &changed.generated_requirements[0];
                changed.generated_requirements[0] = GeneratedRequirement {
                    kind: first.kind.clone(),
                    subject: first.subject.clone(),
                    rule: first.rule.clone(),
                    premises: Vec::new(),
                    evidence: first.evidence.clone(),
                };
            }
            "root" => {
                let other = built("mysql");
                changed.request = other.artifact().request.clone();
            }
            _ => {
                let bytes = replace_bytes(
                    &artifact.request.normalized_bytes,
                    b"\"pietto.emission-contract.v1\"",
                    b"\"wrong\"",
                );
                changed.request = request_with_bytes(&artifact.request, bytes);
            }
        }
        let changed: Arc<dyn EmissionArtifact> = Arc::new(changed);
        let verification = verify_project_sql_emission(&changed, &artifact.request);
        assert!(!verification.issues.is_empty(), "{mutation}: verified");
        let outcome = EmissionOutcome {
            status: case.outcome.status.clone(),
            diagnostics: case.outcome.diagnostics.clone(),
            artifact: Some(changed),
            blockers: case.outcome.blockers.clone(),
            cli_errors: case.outcome.cli_errors.clone(),
            family: case.outcome.family.clone(),
            written: Default::default(),
            changed: Default::default(),
        };
        let bytes = serialize_project_sql_emission(&Arc::new(outcome)).expect("serialized");
        let text = std::str::from_utf8(&bytes).expect("UTF-8");
        let document = loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON");
        let field = |value: &Value, name: &str| crate::forge::field(value, name).clone();
        assert_eq!(
            crate::forge::text(&field(&document, "status")),
            "BLOCKED",
            "{mutation}"
        );
        assert!(
            matches!(field(&document, "artifact"), Value::Null),
            "{mutation}"
        );
        let Value::Array(blockers) = field(&document, "blockers") else {
            panic!("blockers");
        };
        assert_eq!(
            crate::forge::text(&field(&blockers[0], "code")),
            "PIE-B1008",
            "{mutation}"
        );
    }
}

/// `replace(rendered, sql=..., events=...)`.
fn rendered_with(
    rendered: &RenderedSQL,
    sql: Vec<u8>,
    events: Option<Vec<Arc<RenderingEvent>>>,
) -> Arc<RenderedSQL> {
    Arc::new(RenderedSQL {
        ast: rendered.ast.clone(),
        sql,
        events: events.unwrap_or_else(|| rendered.events.clone()),
        expression_ranges: rendered.expression_ranges.clone(),
    })
}

/// The construction stages Python forbids, by the Rust function each one is (a body hook covers
/// every Python alias: `emission.build_sql_ast` and `ast.build_sql_ast` are one function).
const CONSTRUCTION: [&str; 6] = [
    "ast.build_sql_ast",
    "ast.build_requirements",
    "rendering.render_sql",
    "scopes.build_emission_layout",
    "contract._decimal_precision_scale_fact",
    "contract.prepare_project_sql_emission",
];

fn forbidden() {
    panic!("construction during independent inspection")
}

/// tests/test_sql_named_producers.py::test_named_inspection_never_calls_construction_or_rendering
///
/// Inject forbid through `forge-hooks`: every construction stage panics if entered while layout
/// verification, emission verification and serialization run. The last line (the test-side
/// `decode_public` with serialization forbidden too) checks a test helper and retires with it.
#[test]
fn test_named_inspection_never_calls_construction_or_rendering() {
    use pietto_emit::_project::forge_hooks::{Patch, patch};
    let case = built("postgres");
    let outcome = &case.outcome;
    let artifact = case.artifact();
    let data = serialize_project_sql_emission(outcome).expect("serialized");
    let _forbidden: Vec<Patch> = (CONSTRUCTION.iter())
        .map(|name| patch::<fn()>(name, forbidden))
        .collect();
    assert!(verify_emission_layout(
        &case.ast,
        &artifact.request.layout,
        &case.checked
    ));
    let shared: Arc<dyn EmissionArtifact> = outcome.artifact.clone().expect("an artifact");
    assert!(
        verify_project_sql_emission(&shared, &artifact.request)
            .issues
            .is_empty()
    );
    assert_eq!(
        serialize_project_sql_emission(outcome).expect("serialized"),
        data
    );
    // The forbidden stages are live: entering one panics.
    let entered = std::panic::catch_unwind(|| {
        pietto_emit::_project::forge_hooks::called("rendering.render_sql")
    });
    assert!(entered.is_err());
}
