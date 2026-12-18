//! Query-block owner bridges, row sources and typed terminals over a completed explicit-module
//! project. Ported from the Python `tests/test_semantic_query_block.py`, whose subject
//! (`pietto._project.project_query_block`) the native wheel removes.

// These result types are not `Send`/`Sync`; each test builds and reads them on one thread.
#![allow(clippy::arc_with_non_send_sync)]

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition};
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaStatus, build_empty_project_semantic_result,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
};
use pietto_project_core::_project::project_current_joins::ProjectCurrentJoinRegion;
use pietto_project_core::_project::project_final_outputs::{
    ProjectCompletionBlocker, ProjectEffectiveOutputCompletionEntry as Entry,
    ProjectEffectiveOutputCompletionTerminalReason as TerminalReason,
};
use pietto_project_core::_project::project_ir::ProjectIRRelationConstructionState as State;
use pietto_project_core::_project::project_ir_construction::ProjectIRSingleRelationFragment as Fragment;
use pietto_project_core::_project::project_ir_joins::ProjectIRJoinRegion;
use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput;
use pietto_project_core::_project::project_phase62_verification::{
    ProjectPhase62VerificationIssue, ProjectPhase62VerificationIssueKind,
    ProjectPhase62VerificationResult, ProjectPhase62VerificationStatus,
};
use pietto_project_core::_project::project_query_block::{
    ProjectConcreteQueryBlock, ProjectCurrentJoinedRowSource, ProjectNonConcreteQueryBlock,
    ProjectQueryBlockConstructionResult as Built, ProjectQueryBlockNonConcreteReason as Reason,
    ProjectQueryBlockOwnerBridge, ProjectQueryBlockRowSource,
    build_project_query_block_from_join_region, build_project_query_block_from_relation,
};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_semantic::semantic::window_semantics::QueryBlockKind;

const MAIN: &str = "shape CustomerRow:
    id: Int
    customer_key = unique(id)
shape OrderRow:
    id: Int
    customer_id: Int
    amount: Int | None
    order_key = unique(id)
shape ReturnRow:
    id: Int
    customer_id: Int
    amount: Int | None
    return_key = unique(id)
source customers: CustomerRow = postgres.table(\"customers\")
source orders: OrderRow = postgres.table(\"orders\")
source returns: ReturnRow = postgres.table(\"returns\")
query orders_by_customer:
    from orders
    group by:
        customer_id
    select:
        customer_id
        total = sum(amount)
query returns_by_customer:
    from returns
    group by:
        customer_id
    select:
        customer_id
        total = sum(amount)
query direct_unique_join:
    from customers
    let coarse_orders = orders_by_customer
    inner join coarse_orders on customers.id == coarse_orders.customer_id
    select:
        id
query bad_relationship_join:
    from customers
    let coarse_returns = returns_by_customer
    inner join coarse_returns on absent_relationship(customers, coarse_returns)
    select:
        id
table table_bridge:
    from customers
    select:
        id
";

const DISCONNECTED: &str = "shape AuditRow:
    id: Int
source audit_rows: AuditRow = postgres.table(\"audit_rows\")
query audit_result:
    from audit_rows
    select:
        id
";

struct Fixture {
    completed: Arc<ProjectConcreteCompletedSemanticResult>,
    verification: Arc<ProjectPhase62VerificationResult>,
    /// `table_bridge`'s concrete relation fragment.
    ordinary: Fragment,
    /// `direct_unique_join`'s deferred relation fragment.
    deferred: Fragment,
    /// `direct_unique_join`'s current (checked) JOIN region.
    joined: Arc<ProjectCurrentJoinRegion>,
    /// `bad_relationship_join`'s non-concrete Phase-62 JOIN region.
    non_concrete: ProjectIRJoinRegion,
}

fn owner_name(ast: &Ast, owner: &ProjectDeclarationOccurrence) -> Option<String> {
    match &owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => Some(ast.get(*id).name.clone()),
        OccDef::Definition(Definition::QueryDef(id)) => Some(ast.get(*id).name.clone()),
        _ => None,
    }
}

fn fragment_owner(fragment: &Fragment) -> Arc<ProjectDeclarationOccurrence> {
    match fragment {
        Fragment::ProjectIRConcreteSingleRelationFragment(item) => {
            item.semantic_facts().owner.clone()
        }
        Fragment::ProjectIRNonConcreteSingleRelationFragment(item) => {
            item.semantic_facts().owner.clone()
        }
    }
}

fn named(ast: &Ast, owner: &ProjectDeclarationOccurrence, name: &str) -> bool {
    owner_name(ast, owner).as_deref() == Some(name)
}

/// Builds `<tmp>/query_block_<name>` (schema 2, explicit modules) into `ast`.
fn fixture(ast: &mut Ast, name: &str) -> Fixture {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("query_block_{name}"));
    std::fs::create_dir_all(&root).expect("project root");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("pietto.toml");
    std::fs::write(root.join("main.pietto"), MAIN).expect("main");
    std::fs::write(root.join("z_disconnected.pietto"), DISCONNECTED).expect("disconnected");
    let parsed = check_project_parse_only(ast, &StrOrPath::Path(root), None, &BTreeSet::new());
    assert!(parsed.ok());
    let semantic = build_empty_project_semantic_result(ast, &parsed).expect("semantics");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(ast, &semantic).expect("complete project")
    else {
        panic!("the project completes concretely");
    };
    let verification = completed.verification.clone();
    let ast: &Ast = ast;
    let fragments = &verification.root.evaluation.project_plan.fragments;
    let ordinary: Vec<_> = fragments
        .iter()
        .filter(|f| {
            matches!(f, Fragment::ProjectIRConcreteSingleRelationFragment(_))
                && named(ast, &fragment_owner(f), "table_bridge")
        })
        .cloned()
        .collect();
    let deferred: Vec<_> = fragments
        .iter()
        .filter(|f| {
            matches!(f, Fragment::ProjectIRNonConcreteSingleRelationFragment(_))
                && named(ast, &fragment_owner(f), "direct_unique_join")
        })
        .cloned()
        .collect();
    let joined: Vec<_> = completed
        .effective_outputs
        .current_regions
        .iter()
        .filter(|region| named(ast, &region.ledger.owner, "direct_unique_join"))
        .cloned()
        .collect();
    let non_concrete: Vec<_> = verification
        .root
        .join_regions
        .regions
        .iter()
        .filter(|region| named(ast, &region.ledger.owner, "bad_relationship_join"))
        .cloned()
        .collect();
    assert_eq!(
        (
            ordinary.len(),
            deferred.len(),
            joined.len(),
            non_concrete.len()
        ),
        (1, 1, 1, 1)
    );
    Fixture {
        completed,
        verification,
        ordinary: ordinary[0].clone(),
        deferred: deferred[0].clone(),
        joined: joined[0].clone(),
        non_concrete: non_concrete[0].clone(),
    }
}

fn panic_message(f: impl FnOnce()) -> String {
    let payload = catch_unwind(AssertUnwindSafe(f)).expect_err("a refusal");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|text| text.to_string()))
        .unwrap_or_default()
}

fn concrete(built: Built) -> Arc<ProjectConcreteQueryBlock> {
    match built {
        Built::ProjectConcreteQueryBlock(block) => block,
        Built::ProjectNonConcreteQueryBlock(block) => panic!("{:?}", block.reason),
    }
}

fn non_concrete(built: Built) -> Arc<ProjectNonConcreteQueryBlock> {
    match built {
        Built::ProjectNonConcreteQueryBlock(block) => block,
        Built::ProjectConcreteQueryBlock(_) => panic!("a concrete block"),
    }
}

#[test]
fn owner_bridge_reuses_exact_table_and_query_occurrences() {
    let mut ast = Ast::new();
    let built = fixture(&mut ast, "bridge");
    let table_owner = fragment_owner(&built.ordinary);
    let query_owner = built.joined.ledger.owner.clone();
    let table = ProjectQueryBlockOwnerBridge::new(&ast, table_owner.clone());
    let query = ProjectQueryBlockOwnerBridge::new(&ast, query_owner.clone());
    assert!(Arc::ptr_eq(&table.owner, &table_owner));
    assert!(Arc::ptr_eq(&query.owner, &query_owner));
    assert!(table.query_block.kind == QueryBlockKind::Table);
    assert!(query.query_block.kind == QueryBlockKind::Query);
    assert_eq!(table.query_block.relation_name, "table_bridge");
    assert_eq!(query.query_block.relation_name, "direct_unique_join");

    let catalogs = built
        .completed
        .semantic_result
        .module_catalogs
        .clone()
        .expect("catalogs");
    let sources: Vec<_> = catalogs
        .catalogs
        .iter()
        .flat_map(|catalog| catalog.occurrences.iter())
        .filter(|occurrence| {
            matches!(&occurrence.definition,
                OccDef::Definition(Definition::SourceDef(id)) if ast.get(*id).name == "customers")
        })
        .cloned()
        .collect();
    assert_eq!(sources.len(), 1);
    let message = panic_message(|| {
        ProjectQueryBlockOwnerBridge::new(&ast, sources[0].clone());
    });
    assert!(message.contains("TableDef or QueryDef"), "{message}");
}

#[test]
fn relation_outputs_are_retained_exactly_or_publish_no_row_source() {
    let mut ast = Ast::new();
    let built = fixture(&mut ast, "relation");
    let mode = ProjectCompilationMode::ExplicitModules;

    let owner = fragment_owner(&built.ordinary);
    let block = concrete(build_project_query_block_from_relation(
        &ast,
        mode,
        &owner,
        &built.ordinary,
    ));
    assert!(block.state == State::Concrete);
    assert!(block.compilation_mode == mode);
    assert!(Arc::ptr_eq(&block.owner_bridge.owner, &owner));
    let Fragment::ProjectIRConcreteSingleRelationFragment(fragment) = &built.ordinary else {
        unreachable!()
    };
    let ProjectQueryBlockRowSource::ProjectExistingRelationRowSource(source) = &block.row_source
    else {
        panic!("an existing relation row source");
    };
    assert!(Arc::ptr_eq(&source.fragment, fragment));
    assert!(Arc::ptr_eq(&source.semantic_facts.owner, &owner));
    assert!(source.semantic_facts.state.status == ProjectRelationRowSchemaStatus::Concrete);
    assert!(Arc::ptr_eq(&source.output, &fragment.root_relation_output));

    let owner = fragment_owner(&built.deferred);
    let block = non_concrete(build_project_query_block_from_relation(
        &ast,
        mode,
        &owner,
        &built.deferred,
    ));
    let Fragment::ProjectIRNonConcreteSingleRelationFragment(fragment) = &built.deferred else {
        unreachable!()
    };
    assert_eq!(block.reason, Reason::RelationSourceNonConcrete);
    assert!(block.state == fragment.subject.state);
    assert!(Arc::ptr_eq(
        block.relation_fragment.as_ref().expect("its fragment"),
        fragment
    ));
    assert!(block.verification.is_none() && block.join_region.is_none());
}

#[test]
fn current_joined_row_source_retains_final_output_fields_and_history() {
    let mut ast = Ast::new();
    let built = fixture(&mut ast, "joined");
    let region = built.joined.clone();
    let owner = region.ledger.owner.clone();
    let historical = built
        .verification
        .root
        .evaluation
        .project_plan
        .semantic_facts
        .find_owner(&owner);
    assert_eq!(historical.len(), 1);
    assert!(historical[0].state.status == ProjectRelationRowSchemaStatus::Deferred);
    assert!(format!("{:?}", historical[0].state.reason).contains("AuthoredJoinDeferred"));

    let source = Arc::new(ProjectCurrentJoinedRowSource::new(
        built.verification.clone(),
        region.clone(),
    ));
    assert!(Arc::ptr_eq(&source.base_verification, &built.verification));
    assert!(Arc::ptr_eq(&source.region, &region));
    assert!(Arc::ptr_eq(
        &source.historical_semantic_facts,
        &historical[0]
    ));
    let ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output) =
        &region.final_properties.relational.output
    else {
        panic!("a joined output");
    };
    assert!(Arc::ptr_eq(&source.final_output, output));
    assert_eq!(source.fields.len(), output.row_shape.fields.len());
    for (position, (actual, retained)) in source
        .fields
        .iter()
        .zip(&output.row_shape.fields)
        .enumerate()
    {
        assert!(Arc::ptr_eq(actual, retained));
        assert_eq!(actual.field_position, position as i64);
    }

    let bridge = Arc::new(ProjectQueryBlockOwnerBridge::new(&ast, owner.clone()));
    let block = ProjectConcreteQueryBlock::new(
        ProjectCompilationMode::ExplicitModules,
        bridge,
        ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(source.clone()),
    );
    assert!(block.state == State::Concrete);

    // A joined row source keeps its own owner: another owner's bridge is refused.
    let other = Arc::new(ProjectQueryBlockOwnerBridge::new(
        &ast,
        fragment_owner(&built.ordinary),
    ));
    let message = panic_message(|| {
        ProjectConcreteQueryBlock::new(
            ProjectCompilationMode::ExplicitModules,
            other,
            ProjectQueryBlockRowSource::ProjectCurrentJoinedRowSource(source),
        );
    });
    assert!(message.contains("exact owner bridge"), "{message}");
}

#[test]
fn all_compilation_modes_are_exact_and_have_no_fallback() {
    let mut ast = Ast::new();
    let built = fixture(&mut ast, "modes");
    let table_owner = fragment_owner(&built.ordinary);
    let join_owner = built.non_concrete.ledger.owner.clone();
    for (mode, reason) in [
        (ProjectCompilationMode::ExplicitModules, None),
        (
            ProjectCompilationMode::LegacyFlat,
            Some(Reason::LegacyFlatMode),
        ),
        (
            ProjectCompilationMode::PackageRoot,
            Some(Reason::PackageRootMode),
        ),
    ] {
        let relation =
            build_project_query_block_from_relation(&ast, mode, &table_owner, &built.ordinary);
        let join = non_concrete(build_project_query_block_from_join_region(
            &ast,
            mode,
            &join_owner,
            &built.verification,
            &built.non_concrete,
        ));
        assert_eq!(join.reason, reason.unwrap_or(Reason::JoinRegionNonConcrete));
        let Some(reason) = reason else {
            concrete(relation);
            continue;
        };
        let relation = non_concrete(relation);
        assert_eq!(relation.reason, reason);
        assert!(relation.compilation_mode == mode);
        assert!(relation.state == State::Blocked);
        assert!(relation.relation_fragment.is_none());
        assert!(relation.verification.is_none() && relation.join_region.is_none());
    }
}

#[test]
fn join_terminals_retain_their_typed_blocker_and_invalid_verification() {
    let mut ast = Ast::new();
    let built = fixture(&mut ast, "join_terminals");
    let mode = ProjectCompilationMode::ExplicitModules;
    let region = &built.non_concrete;
    let owner = region.ledger.owner.clone();

    let block = non_concrete(build_project_query_block_from_join_region(
        &ast,
        mode,
        &owner,
        &built.verification,
        region,
    ));
    assert_eq!(block.reason, Reason::JoinRegionNonConcrete);
    assert_eq!(format!("{:?}", block.state), format!("{:?}", region.state));
    assert!(Arc::ptr_eq(
        block.verification.as_ref().expect("its verification"),
        &built.verification
    ));
    assert!(Arc::ptr_eq(
        block.join_region.as_ref().expect("its region"),
        region
    ));

    let terminals: Vec<_> = built
        .completed
        .effective_outputs
        .entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::ProjectEffectiveOutputCompletionTerminal(terminal)
                if Arc::ptr_eq(&terminal.owner, &owner) =>
            {
                Some(terminal.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(terminals.len(), 1);
    let terminal = &terminals[0];
    assert!(terminal.reason == TerminalReason::CurrentJoinConditionNonConcrete);
    assert!(terminal.current_region.is_none());
    let ProjectCompletionBlocker::JoinConditions(conditions) = &terminal.blocker else {
        panic!("{:?}", terminal.blocker);
    };
    assert_eq!(conditions.len(), 1);
    assert!(Arc::ptr_eq(&conditions[0].r#use, &region.ledger.uses[0]));
    assert!(conditions[0].expression.is_some());

    let invalid = Arc::new(ProjectPhase62VerificationResult {
        root: built.verification.root.clone(),
        base_verification: built.verification.base_verification.clone(),
        status: ProjectPhase62VerificationStatus::Invalid,
        issues: vec![Arc::new(ProjectPhase62VerificationIssue {
            kind: ProjectPhase62VerificationIssueKind::RootCoherence,
            coordinate: None,
        })],
    });
    let block = non_concrete(build_project_query_block_from_join_region(
        &ast, mode, &owner, &invalid, region,
    ));
    assert_eq!(block.reason, Reason::Phase62VerificationInvalid);
    assert!(block.state == State::Blocked);
    assert!(Arc::ptr_eq(
        block.verification.as_ref().expect("its verification"),
        &invalid
    ));
    assert!(Arc::ptr_eq(
        block.join_region.as_ref().expect("its region"),
        region
    ));
}

#[test]
fn detached_region_and_owner_mismatch_are_rejected() {
    let mut ast = Ast::new();
    let built = fixture(&mut ast, "detached");
    let other = fixture(&mut ast, "detached_other");
    let mode = ProjectCompilationMode::ExplicitModules;
    assert!(!Arc::ptr_eq(&built.verification, &other.verification));

    let message = panic_message(|| {
        build_project_query_block_from_join_region(
            &ast,
            mode,
            &other.non_concrete.ledger.owner,
            &built.verification,
            &other.non_concrete,
        );
    });
    assert!(message.contains("exact verification root"), "{message}");
    let message = panic_message(|| {
        build_project_query_block_from_join_region(
            &ast,
            mode,
            &fragment_owner(&built.ordinary),
            &built.verification,
            &built.non_concrete,
        );
    });
    assert!(message.contains("exact query-block owner"), "{message}");
    for (verification, region) in [
        (&built.verification, &other.joined),
        (&other.verification, &built.joined),
    ] {
        let message = panic_message(|| {
            ProjectCurrentJoinedRowSource::new(verification.clone(), region.clone());
        });
        assert!(
            message.contains("exact base and condition roots"),
            "{message}"
        );
    }
}
