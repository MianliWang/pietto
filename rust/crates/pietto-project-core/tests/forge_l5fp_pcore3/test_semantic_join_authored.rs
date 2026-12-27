//! `tests/test_semantic_join_authored.py`: authored JOINs in a module project (deferred
//! semantics and Project IR, named-input conditions, a forged JOIN marker) and the single-file
//! JOIN stages (`semantic::joins`) over constructed inputs.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, Definition, Id, NodeId, Script};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaReason as Reason, ProjectRelationRowSchemaStatus as Status,
    ProjectRowFieldNullability, ProjectSemanticResult,
};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
};
use pietto_project_core::_project::project_ir::{
    ProjectIRRelationConstructionState, ProjectIRSnapshotScope,
};
use pietto_project_core::_project::project_ir_composition::{
    ProjectIRProjectPlan, build_project_ir_project_plan,
};
use pietto_project_core::_project::project_ir_construction::{
    _reject_concrete_authored_join, ProjectIRAllocationState, ProjectIRSingleRelationFragment,
    build_project_ir_single_relation_fragment,
};
use pietto_project_core::_project::project_ir_evaluation_context::build_project_ir_evaluation_context_stage;
use pietto_project_core::_project::project_ir_verification::{
    ProjectIRVerificationStatus, verify_project_ir_stage,
};
use pietto_project_core::_project::project_join_conditions::ProjectJoinCondition;
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, FromClauseOrJoinClause,
    ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions,
};
use pietto_semantic::py::{SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use pietto_semantic::semantic::analyzer::{analyze_project_namespace, empty_model};
use pietto_semantic::semantic::expressions::ValueTypes;
use pietto_semantic::semantic::joins::{self, JoinChecks, JoinStructure};
use pietto_semantic::semantic::model::{
    CheckMode, EffectiveNullability, JoinFieldRef, JoinInfo, JoinInputInfo, RelationJoinsInfo,
    ResolvedType, RowField, RowSchema, SemanticModel, TypeKind,
};
use pyvalue::PyStr;

use crate::forge::{Project, Stages, py_panic};

const CONFIG: &str = "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n";

/// `_source()`.
const SOURCE: &str = "shape ARow:\n    id: Int\n    b_id: Int\n    c_id: Int\nshape BRow:\n    id: Int\n    c_id: Int\n    b_key = unique(id)\nshape CRow:\n    id: Int\n    c_key = unique(id)\nshape DRow:\n    id: Int\nsource a_rows: ARow = postgres.table(\"a\")\nsource b_rows: BRow = postgres.table(\"b\")\nsource c_rows: CRow = postgres.table(\"c\")\nsource d_rows: DRow = postgres.table(\"d\")\nrelationship ab(a: ARow, b: BRow):\n    a.b_id == b.id\nrelationship bc(b: BRow, c: CRow):\n    b.c_id == c.id\nrelationship ac(a: ARow, c: CRow):\n    a.c_id == c.id\nquery explicit_one:\n    from a_rows\n    let b = b_rows\n    inner join b on ab(a_rows, b)\n    select:\n        id\nquery explicit_multi:\n    from a_rows\n    let b = b_rows\n    left join b on ab(a_rows, b)\n    let c = c_rows\n    left join c on bc(b, c)\n    select:\n        id\nquery branching:\n    from a_rows\n    let b = b_rows\n    inner join b on ab(a_rows, b)\n    let c = c_rows\n    left join c on ac(a_rows, c)\n    select:\n        id\nquery repeated_inputs:\n    from a_rows\n    let first_b = b_rows\n    inner join first_b on ab(a_rows, first_b)\n    let second_b = b_rows\n    inner join second_b on ab(a_rows, second_b)\n    select:\n        id\nquery joined_target:\n    from a_rows\n    let joined = explicit_one\n    inner join joined on True\n    select:\n        id\nquery downstream:\n    from explicit_one\n    select:\n        id\nquery unrelated:\n    from d_rows\n    select:\n        id\n";

/// The module fixture `built`: the semantic result, a plan, the pipeline's plan and
/// verification (`_pietto_ir_pipeline`: plan, evaluation-context stage, `verify_project_ir_stage`)
/// and the completed semantics.
struct Built {
    stages: Stages,
    semantic: Arc<ProjectSemanticResult>,
    plan: Arc<ProjectIRProjectPlan>,
    pipeline_plan: Arc<ProjectIRProjectPlan>,
    pipeline_status: ProjectIRVerificationStatus,
    completed: Arc<ProjectConcreteCompletedSemanticResult>,
}

fn allocation() -> Arc<ProjectIRAllocationState> {
    ProjectIRAllocationState::new(ProjectIRSnapshotScope::new(), 0, 0, 0, 0)
}

fn built(name: &str) -> Built {
    let project = Project::new(name, &[("pietto.toml", CONFIG), ("main.pietto", SOURCE)]);
    let (mut stages, semantic) = project.semantic();
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let attribution = semantic
        .module_attribution_facts
        .as_ref()
        .expect("attribution");
    let plan = build_project_ir_project_plan(&stages.ast, facts, attribution, &allocation());
    let pipeline_plan =
        build_project_ir_project_plan(&stages.ast, facts, attribution, &allocation());
    let stage = build_project_ir_evaluation_context_stage(&pipeline_plan);
    let pipeline_status = verify_project_ir_stage(&stages.ast, &stage).status;
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut stages.ast, &semantic)
            .expect("complete project")
    else {
        panic!("not concrete")
    };
    Built {
        stages,
        semantic,
        plan,
        pipeline_plan,
        pipeline_status,
        completed,
    }
}

/// `_conditions(built, name)`.
fn conditions(b: &Built, name: &str) -> Vec<Arc<ProjectJoinCondition>> {
    let entries = match &b.completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => &set.entries,
        Conditions::ProjectJoinConditionCompletion(completion) => &completion.entries,
    };
    (entries.iter())
        .filter(|condition| condition.ledger.owner.identity.declared_name == name)
        .cloned()
        .collect()
}

/// `_fact(built, name)`.
fn fact(b: &Built, name: &str) -> Arc<ProjectModuleRelationSemanticFacts> {
    let facts = b.semantic.module_semantic_facts.as_ref().expect("facts");
    let matches: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| &environment.relation_facts)
        .filter(|fact| fact.owner.identity.declared_name == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    Arc::clone(&matches[0])
}

fn site_raw(site: &FromClauseOrJoinClause) -> NodeId {
    match site {
        FromClauseOrJoinClause::FromClause(id) => id.raw(),
        FromClauseOrJoinClause::JoinClause(id) => id.raw(),
    }
}

/// tests/test_semantic_join_authored.py::test_join_bearing_semantics_and_project_ir_are_deferred_without_global_failure
///
/// `fragment.root is fragment.root_relation_output is None`: type-enforced, both fields of
/// `ProjectIRNonConcreteSingleRelationFragment` are `()`.
#[test]
fn test_join_bearing_semantics_and_project_ir_are_deferred_without_global_failure() {
    let b = built("join_authored_deferred");
    let joined = fact(&b, "explicit_one");
    let downstream = fact(&b, "downstream");
    let unrelated = fact(&b, "unrelated");
    assert_eq!(
        (joined.state.status, joined.state.reason),
        (Status::Deferred, Reason::AuthoredJoinDeferred)
    );
    assert!(joined.state.schema.is_none());
    assert!(joined.input_state.is_none());
    assert!(
        (joined.base_result_state.as_ref()).is_some_and(|state| Arc::ptr_eq(state, &joined.state))
    );
    assert!(joined.select_facts.iter().all(|fact| fact.field.is_none()));
    assert!(
        joined
            .window_outputs
            .iter()
            .all(|fact| fact.project_fact.is_none())
    );
    assert_eq!(downstream.state.reason, Reason::UpstreamDeferred);
    assert_eq!(unrelated.state.status, Status::Concrete);
    assert_py_err!(
        replace!(
            &*joined => &b.stages.ast;
            state = Arc::clone(&unrelated.state),
            base_result_state = Some(Arc::clone(&unrelated.state)),
        ),
        ValueError,
        "cannot publish a concrete state"
    );

    for plan in [&b.plan, &b.pipeline_plan] {
        let fragments: Vec<_> = (plan.non_concrete_fragments().into_iter())
            .filter(|fragment| {
                fragment.semantic_facts().owner.identity.declared_name == "explicit_one"
            })
            .collect();
        assert_eq!(fragments.len(), 1);
        let fragment = &fragments[0];
        assert_eq!(
            fragment.subject.state,
            ProjectIRRelationConstructionState::Deferred
        );
        assert!(Arc::ptr_eq(
            &fragment.ending_allocation,
            &fragment.starting_allocation
        ));
        assert!(fragment.structural_stage.nodes.is_empty());
        assert!(fragment.structural_stage.outputs.is_empty());
        assert!(fragment.structural_stage.input_slots.is_empty());
        assert!(fragment.structural_stage.uses.is_empty());
        assert!(fragment.logical_stage.operators.is_empty());
        assert!(fragment.property_stage.provided.is_empty());
        assert!(fragment.property_stage.required.is_empty());
        assert!(fragment.property_stage.effects.is_empty());
        assert!(
            (plan.concrete_fragments().iter()).any(|concrete| concrete
                .semantic_facts()
                .owner
                .identity
                .declared_name
                == "unrelated")
        );
    }
    assert_eq!(b.pipeline_status, ProjectIRVerificationStatus::Verified);
}

/// tests/test_semantic_join_authored.py::test_named_join_inputs_keep_branching_repetition_and_left_null_identity
///
/// `replace(one, use=...)` is `ProjectJoinCondition::replace_use` (Python's `__post_init__`).
#[test]
fn test_named_join_inputs_keep_branching_repetition_and_left_null_identity() {
    let b = built("join_authored_named");
    let ast = &b.stages.ast;
    let (ones, multis, branches, repeats) = (
        conditions(&b, "explicit_one"),
        conditions(&b, "explicit_multi"),
        conditions(&b, "branching"),
        conditions(&b, "repeated_inputs"),
    );
    let (
        [one],
        [multi_first, multi_last],
        [branch_first, branch_last],
        [repeated_first, repeated_second],
    ) = (&ones[..], &multis[..], &branches[..], &repeats[..])
    else {
        panic!("one, two, two and two conditions")
    };
    for condition in [
        one,
        multi_first,
        multi_last,
        branch_first,
        branch_last,
        repeated_first,
        repeated_second,
    ] {
        assert!(condition.ready && condition.mode == "M3");
        assert!(ast.get(condition.r#use.clause).uses_named_input);
        assert_eq!(condition.mandatory_equalities.len(), 1);
    }
    let kind = |condition: &ProjectJoinCondition| ast.get(condition.r#use.clause).kind;
    assert_eq!(kind(multi_first), AuthoredJoinKind::Left);
    assert_eq!(kind(multi_last), AuthoredJoinKind::Left);
    assert_eq!(kind(branch_first), AuthoredJoinKind::Inner);
    assert_eq!(kind(branch_last), AuthoredJoinKind::Left);
    for condition in [branch_first, branch_last] {
        let predicate = (condition.environment.predicate_expression.as_ref()).expect("a predicate");
        let [call] = &predicate.calls[..] else {
            panic!("one call")
        };
        assert_eq!(
            call.arguments[0].occurrence,
            site_raw(&condition.ledger.bindings[0].site)
        );
        assert_eq!(call.arguments[1].occurrence, condition.r#use.clause.raw());
        let [equality] = &condition.mandatory_equalities[..] else {
            panic!("one equality")
        };
        assert!(Arc::ptr_eq(
            &equality.left.binding,
            &condition.ledger.bindings[0]
        ));
        assert!(Arc::ptr_eq(
            &equality.right.binding,
            &condition.r#use.target_binding
        ));
    }

    let call = |condition: &ProjectJoinCondition| {
        let predicate = condition.environment.predicate_expression.clone();
        Arc::clone(&predicate.expect("a predicate").calls[0])
    };
    let (first, second) = (call(repeated_first), call(repeated_second));
    assert_eq!(first.template.declaration, second.template.declaration);
    assert_eq!(first.arguments[1].relation, second.arguments[1].relation);
    assert_eq!(
        first.arguments[1].occurrence,
        repeated_first.r#use.clause.raw()
    );
    assert_eq!(
        second.arguments[1].occurrence,
        repeated_second.r#use.clause.raw()
    );
    assert_ne!(
        first.arguments[1].occurrence,
        second.arguments[1].occurrence
    );
    assert_ne!(
        repeated_first.r#use.identity,
        repeated_second.r#use.identity
    );
    assert!(Arc::ptr_eq(
        &repeated_first.r#use.target_binding,
        &repeated_first.ledger.bindings[1]
    ));
    assert!(Arc::ptr_eq(
        &repeated_second.r#use.target_binding,
        &repeated_first.ledger.bindings[2]
    ));
    let (Some(first_output), Some(second_output)) = (
        &repeated_first.r#use.target_binding.output,
        &repeated_second.r#use.target_binding.output,
    ) else {
        panic!("concrete outputs")
    };
    assert!(Arc::ptr_eq(first_output, second_output));

    let [left, right] = &multi_last.references[..] else {
        panic!("two references")
    };
    let (Some(left), Some(right)) = (&left.target, &right.target) else {
        panic!("resolved references")
    };
    assert!(Arc::ptr_eq(
        &left.binding,
        &multi_first.r#use.target_binding
    ));
    assert_eq!(left.nullability, ProjectRowFieldNullability::Nullable);
    assert_eq!(
        left.null_extensions,
        vec![multi_first.r#use.identity.clone()]
    );
    assert!(Arc::ptr_eq(
        &right.binding,
        &multi_last.r#use.target_binding
    ));
    assert_eq!(right.nullability, ProjectRowFieldNullability::NonNull);
    assert_py_err!(
        py_panic(|| one.replace_use(ast, Arc::clone(&repeated_first.r#use))),
        ValueError,
        "exact"
    );
    assert_py_err!(
        replace!(
            &*one.ledger.bindings[0] => ast;
            output = one.r#use.target_binding.output.clone(),
        ),
        ValueError,
        "output must match"
    );
}

/// tests/test_semantic_join_authored.py::test_project_ir_constructor_rejects_a_forged_join_marker
///
/// Python sets `join_clauses` on the live `QueryDef` (`object.__setattr__`); Rust's arena has no
/// in-place node edit (`pietto_ast::ast_nodes::Ast`: private `nodes`, only `push`; no
/// Cell/RefCell/Mutex/atomic field), so that edit is type-enforced (ruling Class I). The rebuilt
/// forgery: `plain`'s concrete facts over a pushed copy of its `QueryDef` carrying the other
/// program's JOIN clause. The constructor's refusal (`_reject_concrete_authored_join`) names the
/// same message; the whole builder fails closed on the detached facts first.
#[test]
fn test_project_ir_constructor_rejects_a_forged_join_marker() {
    let project = Project::new(
        "join_marker",
        &[
            ("pietto.toml", CONFIG),
            (
                "main.pietto",
                "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery plain:\n    from rows\n    select:\n        id\n",
            ),
        ],
    );
    let (mut stages, semantic) = project.semantic();
    let facts = semantic.module_semantic_facts.clone().expect("facts");
    let attribution = semantic
        .module_attribution_facts
        .clone()
        .expect("attribution");
    let fact = (facts.environments.iter())
        .flat_map(|environment| &environment.relation_facts)
        .find(|item| item.owner.identity.declared_name == "plain")
        .cloned()
        .expect("plain");
    let marked = Project::new(
        "join_marker_other",
        &[(
            "main.pietto",
            "query marked:\n    from rows\n    let other = rows\n    inner join other on rows.id == other.id\n    select:\n        id\n",
        )],
    )
    .parse_into(&mut stages.ast);
    let Definition::QueryDef(marked) =
        stages.ast.get(marked.parsed_inputs[0].script).definitions[0]
    else {
        panic!("a query")
    };
    let clause = stages.ast.get(marked).join_clauses[0];
    let OccDef::Definition(Definition::QueryDef(definition)) = fact.owner.definition else {
        panic!("a query")
    };
    assert_eq!(fact.state.status, Status::Concrete);
    assert!(stages.ast.get(definition).join_clauses.is_empty());
    // The real facts build a concrete fragment.
    assert!(matches!(
        build_project_ir_single_relation_fragment(&stages.ast, &fact, &attribution, &allocation()),
        ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(_)
    ));
    let mut node = stages.ast.get(definition).clone();
    node.join_clauses = vec![clause];
    let forged_definition = stages.ast.push(node);
    let forged = Arc::new(ProjectModuleRelationSemanticFacts {
        owner: Arc::new(ProjectDeclarationOccurrence {
            definition: OccDef::Definition(Definition::QueryDef(forged_definition)),
            ..(*fact.owner).clone()
        }),
        ..(*fact).clone()
    });
    assert_py_err!(
        py_panic(|| _reject_concrete_authored_join(&stages.ast, &forged)),
        ValueError,
        "cannot construct a concrete"
    );
    assert_py_err!(
        py_panic(|| build_project_ir_single_relation_fragment(
            &stages.ast,
            &forged,
            &attribution,
            &allocation()
        )),
        ValueError,
        "exact semantic root"
    );
}

/// `_JOIN_FACT_SOURCE`.
const JOIN_FACT_SOURCE: &str = "shape Order:\n    id: Int\n    customer_id: Int\nshape Customer:\n    id: Int\n    name: Text\nsource orders: Order = postgres.table(\"orders\")\nsource customers: Customer = postgres.table(\"customers\")\nrelationship order_customer(o: Order, c: Customer): o.customer_id == c.id\nquery result:\n    from orders\n    let customer = customers\n    inner join customer on order_customer(orders, customer)\n    select:\n        customer.name\n";

/// `_parse(source, path=path)`.
fn parse(source: &str, path: &str) -> (Ast, Id<Script>) {
    let path = PyStr::from(path);
    let parsed = pietto_syntax::parser_api::parse_source(
        source,
        Some(pietto_diag::errors::StrOrPath::Str(&path)),
    );
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    (parsed.nodes, parsed.ast.expect("a script"))
}

/// tests/test_semantic_join_authored.py::test_single_file_join_facts_copy_their_reads_and_default_to_no_joins
///
/// The `mappingproxy` item assignments (`info.field_reads[...] = ...`,
/// `model.relation_joins[...] = ...`) are type-enforced: both maps sit behind `Arc` (no
/// Cell/RefCell/Mutex/atomic field), and the info owns its `IndexMap` (the copy is a move).
#[test]
fn test_single_file_join_facts_copy_their_reads_and_default_to_no_joins() {
    let (ast, script) = parse(JOIN_FACT_SOURCE, "slice10.pietto");
    let definitions = &ast.get(script).definitions;
    let Definition::SourceDef(orders) = definitions[2] else {
        panic!("orders")
    };
    let Definition::SourceDef(customers) = definitions[3] else {
        panic!("customers")
    };
    let Definition::QueryDef(query) = definitions[4] else {
        panic!("result")
    };
    let join = ast.get(query).join_clauses[0];
    let on_clause = ast.get(join).on_clause.expect("an ON clause");
    let read = ast.get(ast.get(query).select_items[0]).expression;
    let resolved = |name: &str| {
        Arc::new(ResolvedType {
            name: name.to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        })
    };
    let field = |key: &str, resolved_type| {
        (
            key.to_owned(),
            Arc::new(RowField {
                name: key.to_owned(),
                resolved_type,
                nullability: EffectiveNullability::NonNull,
                definition: None,
                elements: None,
                digits: Default::default(),
            }),
        )
    };
    let row = Arc::new(RowSchema {
        fields: [
            field("orders.id", resolved("Int")),
            field("orders.customer_id", resolved("Int")),
            field("customer.id", resolved("Int")),
            field("customer.name", resolved("Text")),
        ]
        .into_iter()
        .collect(),
        joined: true,
        ..RowSchema::default()
    });
    let name_read = Arc::new(JoinFieldRef {
        input: 1,
        field: "name".to_owned(),
    });
    let mut reads = IndexMap::from([(read, Arc::clone(&name_read))]);
    let info = Arc::new(RelationJoinsInfo {
        inputs: vec![
            Arc::new(JoinInputInfo {
                ordinal: 0,
                binding: "orders".to_owned(),
                relation: SourceDefOrTableDefOrQueryDef::SourceDef(orders),
                clause: None,
                visible: true,
            }),
            Arc::new(JoinInputInfo {
                ordinal: 1,
                binding: "customer".to_owned(),
                relation: SourceDefOrTableDefOrQueryDef::SourceDef(customers),
                clause: Some(join),
                visible: true,
            }),
        ],
        joins: vec![Arc::new(JoinInfo {
            ordinal: 1,
            clause: join,
            kind: AuthoredJoinKind::Inner,
            mode: "M3".to_owned(),
            source_input: 0,
            source_inferred: false,
            target_input: 1,
            relationship: None,
            step: None,
            equalities: Vec::new(),
            condition: Some(ast.get(on_clause).expression),
            null_extends: Vec::new(),
            latest: None,
        })],
        row_schema: Arc::clone(&row),
        field_reads: reads.clone(),
    });
    reads.clear();
    let model = SemanticModel {
        relation_joins: IndexMap::from([(TableDefOrQueryDef::QueryDef(query), Arc::clone(&info))]),
        ..empty_model(CheckMode::Checked)
    };

    assert_eq!(info.field_reads, IndexMap::from([(read, name_read)]));
    assert_eq!(
        model.relation_joins,
        IndexMap::from([(TableDefOrQueryDef::QueryDef(query), info)])
    );
    assert_eq!(
        row.fields.keys().collect::<Vec<_>>(),
        [
            "orders.id",
            "orders.customer_id",
            "customer.id",
            "customer.name"
        ]
    );
    assert_eq!((row.joined, RowSchema::default().joined), (true, false));
    assert!(empty_model(CheckMode::Checked).relation_joins.is_empty());
}

/// `JOIN_PREFIX` of `_pietto_semantic_joins` (the first relation of a program starts on line 18).
const JOIN_PREFIX: &str = "shape Order:\n    id: Int\n    customer_id: Int | None\n    amount: Int\nshape Customer:\n    id: Int\n    name: Text\n    region_id: Int | None\n    active: Bool | None\nshape Region:\n    id: Int\n    label: Text\nsource orders: Order = postgres.table(\"shop.orders\")\nsource customers: Customer = postgres.table(\"shop.customers\")\nsource regions: Region = postgres.table(\"shop.regions\")\nrelationship order_customer(order: Order, customer: Customer): order.customer_id == customer.id\nrelationship customer_region(customer: Customer, region: Region): customer.region_id == region.id\n";

/// `_SELECT_ID`.
const SELECT_ID: &str = "    select:\n        x = orders.id\n";

/// `_joined_query(body)`.
fn joined_query(body: &str) -> String {
    format!("{JOIN_PREFIX}query q:\n{body}")
}

/// `_pietto_semantic_joins.JoinRun`: one program after `joins.build_join_structures`.
struct JoinRun {
    ast: Ast,
    script: Id<Script>,
    model: Arc<SemanticModel>,
    structures: IndexMap<TableDefOrQueryDef, Arc<JoinStructure>>,
}

impl JoinRun {
    fn relation(&self, name: &str) -> TableDefOrQueryDef {
        TableDefOrQueryDef::of(self.model.relation_symbols[name]).expect("a derived relation")
    }

    /// `run.checks(relation_row_schemas)` with the given source rows (the model's by default).
    fn checks_with(
        &mut self,
        sources: &IndexMap<Id<pietto_ast::ast_nodes::SourceDef>, Arc<RowSchema>>,
        relations: &IndexMap<TableDefOrQueryDef, Arc<RowSchema>>,
    ) -> JoinChecks {
        let shadows =
            pietto_semantic::_builtin_shadows::builtin_shadows(&self.ast, &[], [], &[self.script]);
        let mut values = ValueTypes::new();
        joins::check_join_semantics(
            &mut self.ast,
            &shadows,
            self.script,
            &self.structures,
            &self.model.relation_symbols,
            sources,
            relations,
            &mut values,
            &self.model.type_expansions,
            &[],
            None,
            None,
        )
    }
}

/// `run_joins(source)`: parse, `inline_functions`, `analyze_project_namespace`, then
/// `joins.build_join_structures`.
fn run_joins(source: &str) -> JoinRun {
    let (mut ast, script) = parse(source, "joins.pietto");
    let scope = pietto_semantic::_builtin_shadows::builtin_shadows(&ast, &[], [], &[script]);
    let (script, diagnostics) = pietto_semantic::semantic::inline_functions::inline_functions(
        &mut ast,
        &scope,
        script,
        None,
        &IndexMap::new(),
        &IndexMap::new(),
        None,
        &std::cell::Cell::new(0),
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let result = analyze_project_namespace(&mut ast, script);
    let script = result.script.expect("a script");
    let (structures, _, _) =
        joins::build_join_structures(&ast, script, &result.model.relation_symbols);
    JoinRun {
        ast,
        script,
        model: Arc::clone(&result.model),
        structures,
    }
}

/// `located(diagnostics)`.
fn located(diagnostics: &[Arc<Diagnostic>]) -> Vec<(String, String, i64, i64)> {
    (diagnostics.iter())
        .map(|item| {
            (
                item.code.clone(),
                item.message.as_str().expect("UTF-8").to_owned(),
                item.location.line,
                item.location.column,
            )
        })
        .collect()
}

fn unknown_row() -> Arc<RowSchema> {
    Arc::new(RowSchema {
        is_unknown: true,
        ..RowSchema::default()
    })
}

/// tests/test_semantic_join_authored.py::test_single_file_join_with_an_unknown_input_row_says_so_unless_explained
#[test]
fn test_single_file_join_with_an_unknown_input_row_says_so_unless_explained() {
    let mut run = run_joins(&joined_query(&format!(
        "    from orders\n    let t = tally\n    cross join t\n{SELECT_ID}table tally:\n    from orders\n    select:\n        id\n"
    )));
    let tally = run.relation("tally");
    let query = run.relation("q");
    let mut rows = run.model.relation_row_schemas.clone();
    rows.insert(tally, unknown_row());
    let sources = run.model.source_row_schemas.clone();
    let checks = run.checks_with(&sources, &rows);
    let TableDefOrQueryDef::QueryDef(query_id) = query else {
        panic!("a query")
    };
    assert!(checks.facts.is_empty() && checks.reads.is_empty());
    assert_eq!(checks.unanalysed, vec![run.ast.get(query_id).span.clone()]);
    let message = |name: &str| {
        format!(
            "A JOIN over {name}, whose fields are not known, is not available in single files yet."
        )
    };
    let unexplained = vec![("PIE-S2334".to_owned(), message("tally"), 21, 5)];
    assert_eq!(located(&joins::join_post_pass(&[], &checks)), unexplained);
    // An ERROR inside a relation it reads explains the unknown row.
    let at = |severity| {
        Arc::new(Diagnostic::new(
            "PIE-S2102",
            severity,
            "stand-in",
            Arc::new(SourceLocation::new(
                Some(PyStr::from("joins.pietto")),
                25,
                5,
                None,
                None,
            )),
            None,
        ))
    };
    let explained = at(Severity::Error);
    assert_eq!(
        joins::join_post_pass(&[Arc::clone(&explained)], &checks),
        vec![explained]
    );
    let warning = at(Severity::Warning);
    assert_eq!(
        located(&joins::join_post_pass(&[warning], &checks))[1..],
        unexplained
    );
    let Definition::SourceDef(orders) = run.model.relation_symbols["orders"] else {
        panic!("a source")
    };
    let mut sources = run.model.source_row_schemas.clone();
    sources.insert(orders, unknown_row());
    let relations = run.model.relation_row_schemas.clone();
    let from_checks = run.checks_with(&sources, &relations);
    assert_eq!(
        located(&joins::join_post_pass(&[], &from_checks)),
        vec![("PIE-S2334".to_owned(), message("orders"), 21, 5)]
    );
}

/// tests/test_semantic_join_authored.py::test_single_file_join_input_rows_are_built_for_the_given_relations
#[test]
fn test_single_file_join_input_rows_are_built_for_the_given_relations() {
    let run = run_joins(&joined_query(&format!(
        "    from orders\n    let s = customers\n    where any(order_customer(orders, s) for s in s)\n    let r = regions\n    cross join r\n{SELECT_ID}query bad:\n    from orders\n    cross join nowhere\n{SELECT_ID}query plain:\n    from orders\n{SELECT_ID}query derived:\n    from orders\n    let t = tally\n    cross join t\n{SELECT_ID}table tally:\n    from orders\n    select:\n        total = orders.amount\n"
    )));
    let [query, bad, derived, tally] =
        ["q", "bad", "derived", "tally"].map(|name| run.relation(name));
    let total = Arc::new(RowField {
        name: "total".to_owned(),
        resolved_type: Arc::new(ResolvedType {
            name: "Int".to_owned(),
            kind: TypeKind::Builtin,
            definition: None,
        }),
        nullability: EffectiveNullability::Nullable,
        definition: None,
        elements: None,
        digits: Default::default(),
    });
    let sources = &run.model.source_row_schemas;
    let mut relations = run.model.relation_row_schemas.clone();
    relations.insert(
        tally,
        Arc::new(RowSchema {
            fields: IndexMap::from([("total".to_owned(), Arc::clone(&total))]),
            ..RowSchema::default()
        }),
    );
    let definitions = run.ast.get(run.script).definitions.clone();
    let every =
        joins::joined_input_rows(&run.ast, &definitions, &run.structures, sources, &relations);
    assert_eq!(
        every.keys().copied().collect::<Vec<_>>(),
        [query, bad, derived]
    );
    assert_eq!(every[&bad], unknown_row());
    assert_eq!(
        every[&query].fields.keys().collect::<Vec<_>>(),
        [
            "orders.id",
            "orders.customer_id",
            "orders.amount",
            "r.id",
            "r.label"
        ]
    );
    // One relation builds only its own row; a table input's row is the relation row it is
    // given.
    let TableDefOrQueryDef::QueryDef(derived_id) = derived else {
        panic!("a query")
    };
    let only = joins::joined_input_rows(
        &run.ast,
        &[Definition::QueryDef(derived_id)],
        &run.structures,
        sources,
        &relations,
    );
    assert_eq!(only.keys().copied().collect::<Vec<_>>(), [derived]);
    assert_eq!(only[&derived], every[&derived]);
    assert_eq!(
        only[&derived].fields.keys().skip(3).collect::<Vec<_>>(),
        ["t.total"]
    );
    assert_eq!(
        *only[&derived].fields["t.total"],
        RowField {
            name: "t.total".to_owned(),
            ..(*total).clone()
        }
    );
}

/// Native regression, no Python test (a case that fuzzing found; 0.2.3 raised "Aggregate issue
/// requires exact selected evidence."). A JOIN aggregate `count_distinct(a, b, ...)` with an
/// argument that reads a shape-typed field is refused at its first refused argument with the
/// single-file diagnostic: the shape's PIE-S2314, a field written twice, an expression argument,
/// or a later argument's own unknown field.
#[test]
fn a_joined_count_distinct_of_a_shape_typed_field_is_refused_as_in_a_single_file() {
    let source = |arguments: &str| {
        format!(
            "shape Customer:\n    id: Int\n    name: Text\nshape Order:\n    id: Int\n    customer_id: Int\n    status: Order\nsource customers: Customer = postgres.table(\"c\")\nsource orders: Order = postgres.table(\"o\")\nquery q:\n    from orders\n    inner join customers on customers.id == orders.customer_id\n    group by customers.name\n    select n = count_distinct({arguments})\n"
        )
    };
    let wrong_type = "Aggregate function count_distinct expects Bool, Int, Float, Decimal, Text, Date, Timestamp, Duration, Instant, or UUID field argument, got Order";
    for (arguments, code, message, column) in [
        ("orders.status, customers.id", "PIE-S2314", wrong_type, 31),
        ("customers.id, orders.status", "PIE-S2314", wrong_type, 45),
        (
            "orders.status, orders.status",
            "PIE-S2104",
            "Invalid arguments for aggregate count_distinct: orders.status is written twice; write `count_distinct(orders.status)`",
            46,
        ),
        (
            "orders.status, customers.id + 1",
            "PIE-S2315",
            "Aggregate function count_distinct of several columns requires a direct field for each argument; expression arguments are not supported",
            46,
        ),
        (
            "customers.name, orders.status, nope.id",
            "PIE-S2102",
            "Unknown field: nope.id",
            62,
        ),
    ] {
        let project = Project::new(
            "joined_count_distinct_shape",
            &[("pietto.toml", CONFIG), ("main.pietto", &source(arguments))],
        );
        let (_, completed) = project.completed();
        assert!(!completed.ok, "{arguments}");
        assert_eq!(
            located(&completed.diagnostics),
            [(code.to_owned(), message.to_owned(), 14, column)],
            "{arguments}"
        );
    }
}
