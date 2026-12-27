//! `tests/test_project_capability_lineage.py`: named-window lowering decisions forged past the
//! semantic composition rules.

use std::sync::Arc;

use pietto_ir::ir::model::{
    ExpressionIR, NamedWindowBaseIR, NamedWindowDeclarationIR, NamedWindowLocalSpecIR,
    NamedWindowUseIR, RelationIR, ScriptIR, WindowCallIR, WindowUseKindIR,
};
use pietto_sql::sql::render::SqlErrorKind;
use pietto_sql::sql::window_strategy::{
    NamedWindowLoweringDecision, NamedWindowLoweringStrategy as Strategy,
    WindowTargetDialect as Dialect, WindowTargetEvidenceOutcome, decide_named_window_lowering,
    window_runtime_semantically_equal,
};

use super::{compile, last_relation};

const PREFIX: &str = "shape Row:\n    id: Int\n    value: Int | None\n    category: Text | None\n    id_key = unique(id)\n";
const DIALECTS: [(&str, Dialect); 2] = [
    ("postgres.table", Dialect::Postgresql),
    ("mysql.table", Dialect::Mysql),
];

fn source(connector: &str, selections: &str, declarations: &str) -> String {
    format!(
        "{PREFIX}source rows: Row = {connector}(\"rows\")\nquery result:\n    from rows\n\
         {declarations}    select:\n{selections}"
    )
}

fn compiled(text: &str) -> (ScriptIR, Arc<RelationIR>) {
    let script_ir = compile(text);
    let relation = last_relation(&script_ir);
    (script_ir, relation)
}

fn decision(relation: &Arc<RelationIR>, dialect: Dialect) -> Arc<NamedWindowLoweringDecision> {
    decide_named_window_lowering(relation, dialect)
        .expect("a decision")
        .expect("named windows")
}

/// `_unsupported_details`
fn unsupported_details(relation: &Arc<RelationIR>, dialect: Dialect) -> (Strategy, Vec<String>) {
    let decision = decision(relation, dialect);
    let details = (decision.evidence.iter())
        .filter(|item| item.outcome == WindowTargetEvidenceOutcome::Unsupported)
        .map(|item| item.detail.clone())
        .collect();
    (decision.strategy, details)
}

/// `_emit`
fn emit(script_ir: &ScriptIR, dialect: Dialect) -> String {
    let emitted = match dialect {
        Dialect::Postgresql => pietto_sql::sql::postgres::emit_postgres_sql(script_ir),
        Dialect::Mysql => pietto_sql::sql::mysql::emit_mysql_sql(script_ir, false).expect("emits"),
    };
    assert!(emitted.diagnostics.is_empty() && emitted.artifacts.len() == 1);
    emitted.artifacts[0].sql.clone()
}

/// `_rank`: a MySQL rank, BIGINT UNSIGNED there, is cast to SIGNED.
fn rank(call: &str, dialect: Dialect) -> String {
    match dialect {
        Dialect::Postgresql => call.to_owned(),
        Dialect::Mysql => format!("CAST({call} AS SIGNED)"),
    }
}

fn dialect_name(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Postgresql => "postgresql",
        Dialect::Mysql => "mysql",
    }
}

fn names(declarations: &[Arc<NamedWindowDeclarationIR>]) -> Vec<&str> {
    declarations.iter().map(|item| item.name.as_str()).collect()
}

/// `replace(decision, emission_declarations=...)`, whose `__post_init__` runs again.
fn assert_emission_refused(
    decision: &NamedWindowLoweringDecision,
    emission: Vec<Arc<NamedWindowDeclarationIR>>,
    pattern: &str,
) {
    let forged = NamedWindowLoweringDecision {
        emission_declarations: emission,
        ..decision.clone()
    };
    let error = forged.__post_init__().expect_err("refused");
    assert_eq!(error.kind, SqlErrorKind::ValueError);
    assert!(error.message.contains(pattern), "{}", error.message);
}

/// tests/test_project_capability_lineage.py::test_mysql_preserves_reachable_source_order_with_forward_references
#[test]
fn test_mysql_preserves_reachable_source_order_with_forward_references() {
    let (script_ir, relation) = compiled(&source(
        "mysql.table",
        "        result = row_number() window child\n",
        "    let child = window base\n    let unused = window(order by value)\n    \
         let base = window(order by id)\n",
    ));
    let decision = decision(&relation, Dialect::Mysql);
    assert_eq!(decision.strategy, Strategy::NativePreserve);
    assert_eq!(names(&decision.reachable_declarations), ["child", "base"]);
    assert_eq!(names(&decision.emission_declarations), ["child", "base"]);
    let reversed = decision
        .emission_declarations
        .iter()
        .rev()
        .cloned()
        .collect();
    assert_emission_refused(&decision, reversed, "source order");
    let mut duplicated = decision.emission_declarations.clone();
    duplicated.push(duplicated.last().unwrap().clone());
    assert_emission_refused(&decision, duplicated, "source order");
    let sql = emit(&script_ir, Dialect::Mysql);
    assert!(
        sql.contains("WINDOW\n    `child` AS (`base`),\n    `base` AS"),
        "{sql}"
    );
    assert!(!sql.contains("unused"));
}

/// tests/test_project_capability_lineage.py::test_postgresql_uses_stable_base_first_topological_order
#[test]
fn test_postgresql_uses_stable_base_first_topological_order() {
    let (script_ir, relation) = compiled(&source(
        "postgres.table",
        "        first = row_number() window child\n        second = rank() window independent\n",
        "    let child = window base\n    let independent = window(order by value)\n    \
         let base = window(order by id)\n",
    ));
    let decision = decision(&relation, Dialect::Postgresql);
    assert_eq!(decision.strategy, Strategy::NativeReorder);
    assert_eq!(
        names(&decision.emission_declarations),
        ["independent", "base", "child"]
    );
    assert_emission_refused(
        &decision,
        decision.reachable_declarations.clone(),
        "stable topology",
    );
    let sql = emit(&script_ir, Dialect::Postgresql);
    let clause = sql.split_once("\nWINDOW\n").unwrap().1;
    let at = |name: &str| clause.find(&format!("\"{name}\" AS")).unwrap();
    assert!(at("independent") < at("base") && at("base") < at("child"));
}

/// tests/test_project_capability_lineage.py::test_copy_adding_order_to_an_ordered_base_falls_back_inline
#[test]
fn test_copy_adding_order_to_an_ordered_base_falls_back_inline() {
    for (connector, dialect) in DIALECTS {
        for copies in [
            "    let child = window base\n",
            "    let child = window mid\n    let mid = window base\n",
        ] {
            let (_script_ir, relation) = compiled(&source(
                connector,
                "        result = row_number() window child\n",
                &format!("{copies}    let base = window(order by id)\n"),
            ));
            let (child, rest) = relation.named_windows.split_first().unwrap();
            let ordered_child = Arc::new(NamedWindowDeclarationIR {
                local_spec: Arc::new(NamedWindowLocalSpecIR {
                    order_by: rest.last().unwrap().local_spec.order_by.clone(),
                    ..(*child.local_spec).clone()
                }),
                ..(**child).clone()
            });
            let forged = Arc::new(RelationIR {
                named_windows: [vec![ordered_child], rest.to_vec()].concat(),
                ..(*relation).clone()
            });
            assert_eq!(
                unsupported_details(&forged, dialect),
                (
                    Strategy::InlineExact,
                    vec![format!(
                        "{} cannot add ORDER BY to an ordered named base",
                        dialect_name(dialect)
                    )]
                ),
                "{connector} {copies:?}"
            );
        }
    }
}

/// tests/test_project_capability_lineage.py::test_an_unordered_base_cycle_fails_closed
#[test]
fn test_an_unordered_base_cycle_fails_closed() {
    for (connector, dialect) in DIALECTS {
        let (_script_ir, relation) = compiled(&source(
            connector,
            "        result = row_number() window a(order by id)\n",
            "    let a = window b\n    let b = window(partition by category)\n",
        ));
        let [a, b] = relation.named_windows.as_slice() else {
            panic!("two named windows");
        };
        let cyclic_b = Arc::new(NamedWindowDeclarationIR {
            base: Some(Arc::new(NamedWindowBaseIR {
                spelling: "a".into(),
                target: a.occurrence.clone(),
            })),
            local_spec: Arc::new(NamedWindowLocalSpecIR {
                partition_by: Vec::new(),
                ..(*b.local_spec).clone()
            }),
            ..(**b).clone()
        });
        let forged = Arc::new(RelationIR {
            named_windows: vec![a.clone(), cyclic_b],
            ..(*relation).clone()
        });
        let error = decide_named_window_lowering(&forged, dialect).expect_err("a cycle");
        assert_eq!(error.kind, SqlErrorKind::ValueError);
        assert!(
            error.message.contains("no topological order"),
            "{}",
            error.message
        );
    }
}

fn window_calls(relation: &RelationIR) -> Vec<Arc<WindowCallIR>> {
    (relation.projections.iter())
        .filter_map(|projection| match &projection.expression {
            ExpressionIR::WindowCallIR(call) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

/// tests/test_project_capability_lineage.py::test_empty_extended_named_windows_keep_copy_identity_and_default_frames
///
/// The Python test's second refusal, `replace(direct.occurrence, kind=WindowUseKind.INLINE)`
/// (an AST kind where the IR kind belongs, `TypeError`), is type-enforced: the field is
/// `WindowUseOccurrenceIR.kind: WindowUseKindIR`, which holds only the two IR kinds. The authored
/// AST kinds are asserted through the IR kinds that mirror them.
#[test]
fn test_empty_extended_named_windows_keep_copy_identity_and_default_frames() {
    for (connector, dialect) in DIALECTS {
        let (script_ir, relation) = compiled(&format!(
            "{PREFIX}source rows: Row = {connector}(\"rows\")\nquery result:\n    from rows\n    \
             let root = window()\n    let ordered = window root(order by id)\n    select:\n        \
             ranked_direct = row_number() window ordered\n        \
             ranked_copy = row_number() window ordered()\n        \
             value_direct = first_value(value) window ordered\n        \
             value_copy = first_value(value) window ordered()\n"
        ));
        let calls = window_calls(&relation);
        assert_eq!(calls.len(), 4);
        let kinds = [
            WindowUseKindIR::NamedDirect,
            WindowUseKindIR::NamedExtended,
            WindowUseKindIR::NamedDirect,
            WindowUseKindIR::NamedExtended,
        ];
        for (ordinal, (call, kind)) in calls.iter().zip(kinds).enumerate() {
            let named = call.named_use.as_ref().expect("a named use");
            assert_eq!(named.occurrence.kind, kind);
            assert_eq!(named.occurrence.selected_output_ordinal, ordinal as i64);
            assert!(!named.local_spec.has_components());
            assert!(!call.spec.order_by.is_empty());
        }
        assert!(window_runtime_semantically_equal(&calls[0], &calls[1]));
        assert!(window_runtime_semantically_equal(&calls[2], &calls[3]));
        let direct = calls[0].named_use.as_ref().unwrap();
        let forged = NamedWindowUseIR {
            local_spec: Arc::new(NamedWindowLocalSpecIR {
                order_by: calls[0].spec.order_by.clone(),
                ..(*direct.local_spec).clone()
            }),
            ..(**direct).clone()
        };
        let error = forged.__post_init__().expect_err("refused");
        assert_eq!(error.kind, pyvalue::PyErrorKind::ValueError);
        assert!(error.message.contains("kind must match local components"));
        let (native, quote, exclusion) = match dialect {
            Dialect::Postgresql => (Strategy::NativeReorder, "\"", " EXCLUDE NO OTHERS"),
            Dialect::Mysql => (Strategy::NativePreserve, "`", ""),
        };
        assert_eq!(unsupported_details(&relation, dialect), (native, vec![]));
        let sql = emit(&script_ir, dialect);
        for (over, alias) in [
            ("\"ordered\"", "ranked_direct"),
            ("(\"ordered\")", "ranked_copy"),
        ] {
            let expected = format!(
                "{} AS \"{alias}\"",
                rank(&format!("ROW_NUMBER() OVER {over}"), dialect)
            );
            assert!(sql.contains(&expected.replace('"', quote)), "{sql}");
        }
        let window =
            format!("(\"ordered\" RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW{exclusion})");
        // MySQL computes a repeated OVER clause apart, so its two calls read one name.
        let over = match dialect {
            Dialect::Postgresql => window.clone(),
            Dialect::Mysql => {
                let shared = format!("\"__pietto_window\" AS {window}").replace('"', quote);
                assert_eq!(sql.matches(&shared).count(), 1, "{sql}");
                "\"__pietto_window\"".to_owned()
            }
        };
        for alias in ["value_direct", "value_copy"] {
            let expected = format!("FIRST_VALUE(\"value\") OVER {over} AS \"{alias}\"");
            assert!(sql.contains(&expected.replace('"', quote)), "{sql}");
        }
    }
}
