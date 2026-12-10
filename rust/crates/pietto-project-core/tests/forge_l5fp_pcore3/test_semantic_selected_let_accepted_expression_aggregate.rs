//! `tests/test_semantic_selected_let_accepted_expression_aggregate.py`: the aggregate and grouped
//! wrappers accept a relation-level LET scope only when it is absent or concrete.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_core::_project::aggregate_grouped_schema::{
    _build_project_aggregate_schema_attempt, _build_project_grouped_schema_attempt,
};
use pietto_project_core::_project::let_scope_facts::{
    _RelationDefinition, ProjectLetScopeFactsReason as Reason,
    ProjectLetScopeFactsStatus as Status, ProjectRelationLetScopeFacts,
    build_project_relation_let_scope_facts,
};

use super::common::{Inputs, built, fallback, let_clause};

const USERS: &str = "shape User:\n    active: Bool\n    optional_active: Bool | None\n    amount: Int\n    tax: Int | None\n    discount: Int\n    score: Float\n    weight: Float | None\n    price: Decimal\n    fee: Decimal | None\n    status: Text\n    region: Text | None\n    created_at: Timestamp\n    customer_id: UUID\n    raw: Bytes\n    payload: Json\n    anything: Any | None\nsource users: User = postgres.table(\"users\")\n";

/// `_relation_body(relation_kind="query", name="candidate", grouped=grouped,
/// let_lines=("gross = amount + tax",), select_lines=("total = sum(gross)",))`.
fn relation_body(grouped: bool) -> String {
    let mut body = "query candidate:\n    from users\n    let gross = amount + tax\n".to_owned();
    if grouped {
        body += "    group by:\n        region\n";
    }
    body += "    select:\n";
    if grouped {
        body += "        region\n";
    }
    body + "        total = sum(gross)\n"
}

/// tests/test_semantic_selected_let_accepted_expression_aggregate.py::test_wrappers_build_one_relation_level_let_scope_and_accept_only_absent_or_concrete
///
/// inject (stub): Python replaces `build_project_relation_let_scope_facts` with one that returns
/// a non-concrete scope over the relation's own LET clause. The Rust attempt builders take that
/// scope as their `let_scope_facts` argument (the wrappers pass `None` and build it once, from
/// `definition`, `input_schema` and `upstream_definition`, as Python's recorded call); the
/// forged scope is passed there and refused. The control: the same relation's real scope,
/// passed the same way, is accepted.
#[test]
fn test_wrappers_build_one_relation_level_let_scope_and_accept_only_absent_or_concrete() {
    for grouped in [false, true] {
        for (status, reason) in [
            (Status::Unknown, Reason::LetDiagnosticsSuppressed),
            (Status::Deferred, Reason::UpstreamDeferred),
            (Status::Blocked, Reason::UpstreamBlocked),
        ] {
            let mut i = Inputs::new(
                built(
                    &format!("let_scope_{grouped}_{status:?}"),
                    &format!("{USERS}{}", relation_body(grouped)),
                    false,
                ),
                "candidate",
            );
            let clause = let_clause(&i.b.ast, &i.definition).expect("a let clause");
            let bindings = i.b.ast.get(clause).bindings.clone();
            let binding_expressions: IndexMap<_, _> = (bindings.iter())
                .map(|binding| {
                    (
                        i.b.ast.get(*binding).name.clone(),
                        i.b.ast.get(*binding).expression,
                    )
                })
                .collect();
            let forged = Arc::new(ProjectRelationLetScopeFacts {
                status,
                reason,
                clause: Some(clause),
                bindings,
                binding_expressions,
                value_types: IndexMap::new(),
                binding_value_types: IndexMap::new(),
                definition: None,
                input_schema: None,
                upstream_definition: None,
                input_state: None,
                expression_value_types: IndexMap::new(),
                diagnostics: Vec::new(),
                existence_values: Vec::new(),
            });
            let real = build_project_relation_let_scope_facts(
                &i.b.ast,
                &i.definition,
                Some(&i.input_schema),
                Some(&_RelationDefinition::SourceDef(i.upstream_source())),
                None,
                None,
                &[],
            );
            let definition = i.definition.clone();
            let attempt = |i: &mut Inputs, scope: &Arc<ProjectRelationLetScopeFacts>| {
                let build = if grouped {
                    _build_project_grouped_schema_attempt
                } else {
                    _build_project_aggregate_schema_attempt
                };
                build(
                    &mut i.b.ast,
                    &definition,
                    &Arc::clone(&i.input_schema),
                    &Arc::clone(&i.upstream),
                    &fallback(),
                    Some(scope),
                    false,
                    None,
                )
            };
            assert!(
                attempt(&mut i, &real).facts.is_some(),
                "the real scope is concrete"
            );
            assert!(
                attempt(&mut i, &forged).facts.is_none(),
                "{grouped} {status:?}"
            );
        }
    }
}
