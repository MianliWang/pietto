//! `tests/test_semantic_relationship_declarations.py`: the predicate binder,
//! the modern-input normalizer and the join key proofs on hand-built or
//! forged inputs. Python's `_predicate_example()` builds its script by hand
//! (every node at 1:1); here the same declarations are parsed from source
//! text (`PREDICATES`), its template checked by `analyze`, and the call is the
//! parsed `ActiveParent(customers, parent)`. Diagnostic locations are the
//! call's own (the call's, or each argument's; Python's are the shared 1:1 span).

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, BinaryExpr, CallExpr, Definition, Expr, Id, LiteralValue, NameExpr, QueryDef, Script,
    SelectItem, ShapeDef, SourceDef, UnaryExpr,
};
use pietto_diag::errors::Diagnostic;
use pietto_semantic::_builtin_shadows::ShadowScope;
use pietto_semantic::py::{ShapeDefOrRowSchema, SourceDefOrTableDefOrQueryDef, TableDefOrQueryDef};
use pietto_semantic::semantic::join_fanout::join_fanout_proofs;
use pietto_semantic::semantic::model::{RelationshipCallInfo, RelationshipTemplateInfo};
use pietto_semantic::semantic::modern_inputs::normalize_query_names;
use pietto_semantic::semantic::relationship_predicates::{
    RelationshipCallFailure, RowCandidate, bind_relationship_expression, mandatory_field_equalities,
};

use crate::forge;
use crate::forge_l5fp_sem1::common::{codes, message, replaced};

const PATH: &str = "predicates.pietto";

const SHAPE: &str = "shape Customer:\n    id: Int\n    parent_id: Int\n    status: Text | None\n";
const SOURCE: &str = "source customers: Customer = postgres.table(\"customers\")\n";
const TEMPLATE: &str = "relationship ActiveParent(child: Customer, parent: Customer):\n    child.parent_id == parent.id and parent.status == \"active\"\n";
const OWNER: &str = "query q:\n    from customers\n    let parent = customers\n    left join parent on ActiveParent(customers, parent)\n    select:\n        id = customers.id\n";

/// `_predicate_example()` from source text.
struct Example {
    ast: Ast,
    shape: Id<ShapeDef>,
    source: Id<SourceDef>,
    owner: Id<QueryDef>,
    templates: Vec<Arc<RelationshipTemplateInfo>>,
    call: Id<CallExpr>,
}

type Bound = (
    Expr,
    Vec<Arc<RelationshipCallInfo>>,
    Vec<Arc<Diagnostic>>,
    Vec<Arc<RelationshipCallFailure>>,
);

fn example() -> Example {
    let text = [SHAPE, SOURCE, TEMPLATE, OWNER].concat();
    let (ast, script, result) = forge::analyze(&text, PATH);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let definitions = &ast.get(script).definitions;
    let (Definition::ShapeDef(shape), Definition::SourceDef(source)) =
        (&definitions[0], &definitions[1])
    else {
        panic!("shape and source first")
    };
    let owner = forge::last_query(&ast, script);
    let join = ast.get(ast.get(owner).join_clauses[0]);
    let on = join.on_clause.expect("an ON clause");
    let Expr::CallExpr(call) = ast.get(on).expression else {
        panic!("the ON is the call")
    };
    Example {
        shape: *shape,
        source: *source,
        owner,
        templates: result.model.relationship_templates.clone(),
        call,
        ast,
    }
}

impl Example {
    fn first_occurrence(&self) -> pietto_ast::ast_nodes::NodeId {
        self.ast.get(self.owner).from_clause.raw()
    }

    fn join(&self) -> pietto_ast::ast_nodes::NodeId {
        self.ast.get(self.owner).join_clauses[0].raw()
    }

    fn on_clause(&self) -> pietto_ast::ast_nodes::NodeId {
        let join = self.ast.get(self.ast.get(self.owner).join_clauses[0]);
        join.on_clause.expect("an ON clause").raw()
    }

    /// `(occurrence, source, shape)` of one resolver answer.
    fn row(&self, occurrence: pietto_ast::ast_nodes::NodeId, shape: Id<ShapeDef>) -> RowCandidate {
        (
            occurrence,
            SourceDefOrTableDefOrQueryDef::SourceDef(self.source),
            Some(ShapeDefOrRowSchema::ShapeDef(shape)),
        )
    }

    /// `bind_relationship_expression(expression, templates=..., declared_names={"ActiveParent"},
    /// resolve_row=..., owner=owner, context=..., scalar_names=..., scalar_argument_names=...)`.
    fn bind(
        &mut self,
        expression: Expr,
        templates: &[Arc<RelationshipTemplateInfo>],
        resolve_row: &dyn Fn(&Ast, Id<NameExpr>) -> Vec<RowCandidate>,
        context: pietto_ast::ast_nodes::NodeId,
        scalar: (&[&str], &[&str]),
    ) -> Bound {
        let set = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        let declared: BTreeSet<String> = set(&["ActiveParent"]);
        let scalar_names: BTreeSet<String> = set(scalar.0);
        let scalar_argument_names: BTreeSet<String> = set(scalar.1);
        bind_relationship_expression(
            &mut self.ast,
            &ShadowScope::default(),
            expression,
            templates,
            &declared,
            resolve_row,
            None,
            &TableDefOrQueryDef::QueryDef(self.owner),
            context,
            &scalar_names,
            &scalar_argument_names,
            None,
            None,
            0,
            0,
            None,
            None,
        )
    }

    /// `(item.location.line, item.location.column)` of the call.
    fn call_location(&self) -> (i64, i64) {
        let span = &self.ast.get(self.call).span;
        (i64::from(span.line), i64::from(span.column))
    }
}

/// `_located(diagnostics)`.
fn located(diagnostics: &[Arc<Diagnostic>]) -> Vec<(String, String, i64, i64)> {
    diagnostics
        .iter()
        .map(|item| {
            (
                item.code.clone(),
                message(item),
                item.location.line,
                item.location.column,
            )
        })
        .collect()
}

/// `failure.call is call and failure.expression is expanded` and every
/// retained diagnostic is the reported one, in order.
fn assert_failures_retain(
    failures: &[Arc<RelationshipCallFailure>],
    diagnostics: &[Arc<Diagnostic>],
) {
    let retained: Vec<&Arc<Diagnostic>> = failures.iter().flat_map(|f| &f.diagnostics).collect();
    assert_eq!(retained.len(), diagnostics.len());
    assert!(
        retained
            .iter()
            .zip(diagnostics)
            .all(|(a, b)| Arc::ptr_eq(a, b))
    );
}

fn binary(ast: &Ast, expression: Expr) -> &BinaryExpr {
    let Expr::BinaryExpr(id) = expression else {
        panic!("not a BinaryExpr: {expression:?}")
    };
    ast.get(id)
}

/// tests/test_semantic_relationship_declarations.py::test_row_predicate_keeps_self_join_occurrences_and_filter
#[test]
fn test_row_predicate_keeps_self_join_occurrences_and_filter() {
    let mut ex = example();
    let (from, join, shape) = (ex.first_occurrence(), ex.join(), ex.shape);
    let rows = |occurrence| ex.row(occurrence, shape);
    let (from_row, join_row) = (rows(from), rows(join));
    let resolve = move |ast: &Ast, argument: Id<NameExpr>| match ast.get(argument).name.as_str() {
        "customers" => vec![from_row.clone()],
        "parent" => vec![join_row.clone()],
        other => panic!("no row {other}"),
    };
    let (call, templates, context) = (ex.call, ex.templates.clone(), ex.on_clause());
    let (expanded, uses, diagnostics, failures) = ex.bind(
        Expr::CallExpr(call),
        &templates,
        &resolve,
        context,
        (&[], &[]),
    );
    assert!(diagnostics.is_empty() && failures.is_empty());
    let [use_] = uses.as_slice() else {
        panic!("one use")
    };
    assert!(use_.call == call && Arc::ptr_eq(&use_.template, &templates[0]));
    assert_eq!(use_.arguments[0].occurrence, from);
    assert_eq!(use_.arguments[1].occurrence, join);
    let source = SourceDefOrTableDefOrQueryDef::SourceDef(ex.source);
    assert!(use_.arguments[0].relation == source && use_.arguments[1].relation == source);
    let ast = &ex.ast;
    let and = binary(ast, expanded);
    assert_eq!(and.operator, "and");
    let Expr::ComparisonExpr(right) = and.right else {
        panic!("a comparison")
    };
    let Expr::LiteralExpr(active) = ast.get(right).right else {
        panic!("a literal")
    };
    assert!(matches!(&ast.get(active).value, LiteralValue::Str(value) if &**value == "active"));
    let [equality] = use_.mandatory_equalities.as_slice() else {
        panic!("one mandatory equality")
    };
    let parts = |expression: Expr| match expression {
        Expr::DottedNameExpr(id) => ast.get(id).parts.clone(),
        other => panic!("not dotted: {other:?}"),
    };
    assert_eq!(parts(ast.get(*equality).left), ["customers", "parent_id"]);
    assert_eq!(parts(ast.get(*equality).right), ["parent", "id"]);
}

/// tests/test_semantic_relationship_declarations.py::test_row_predicate_refuses_shape_lookalikes_and_ambiguous_occurrences
///
/// `replace(shape)` is a copy of the parsed shape node (same bytes, a new arena identity).
#[test]
fn test_row_predicate_refuses_shape_lookalikes_and_ambiguous_occurrences() {
    for duplicate in [false, true] {
        let mut ex = example();
        let lookalike = replaced(&mut ex.ast, ex.shape, |_| {});
        let from = ex.first_occurrence();
        let rows: Vec<RowCandidate> = if duplicate {
            vec![ex.row(from, ex.shape); 2]
        } else {
            vec![ex.row(from, lookalike)]
        };
        let resolve = move |_: &Ast, _: Id<NameExpr>| rows.clone();
        let (call, templates, context) = (ex.call, ex.templates.clone(), ex.owner.raw());
        let (result, uses, diagnostics, failures) = ex.bind(
            Expr::CallExpr(call),
            &templates,
            &resolve,
            context,
            (&[], &[]),
        );
        assert_eq!(result, Expr::CallExpr(call));
        assert!(uses.is_empty());
        let [failure] = failures.as_slice() else {
            panic!("one failure")
        };
        assert!(failure.call == call && Expr::CallExpr(failure.expression) == result);
        assert_failures_retain(&failures, &diagnostics);
        assert_eq!(diagnostics.len(), 2);
        let needle = if duplicate {
            "Ambiguous"
        } else {
            "different shape identity"
        };
        assert!(
            diagnostics
                .iter()
                .all(|item| message(item).contains(needle))
        );
    }
}

/// tests/test_semantic_relationship_declarations.py::test_row_predicate_or_not_are_values_without_mandatory_equality_proofs
#[test]
fn test_row_predicate_or_not_are_values_without_mandatory_equality_proofs() {
    let mut ex = example();
    let call = ex.call;
    let shifted = replaced(&mut ex.ast, call, |node| {
        node.span = forge::columns(&node.span, 2, node.span.end_column);
    });
    let span = ex.ast.get(call).span.clone();
    let not = ex.ast.push(UnaryExpr {
        span: span.clone(),
        operator: "not".into(),
        operand: Expr::CallExpr(shifted),
    });
    let expression = Expr::BinaryExpr(ex.ast.push(BinaryExpr {
        span,
        left: Expr::CallExpr(call),
        operator: "or".into(),
        right: Expr::UnaryExpr(not),
    }));
    let (from, join, shape) = (ex.first_occurrence(), ex.join(), ex.shape);
    let (from_row, join_row) = (ex.row(from, shape), ex.row(join, shape));
    let resolve = move |ast: &Ast, argument: Id<NameExpr>| {
        if ast.get(argument).name == "customers" {
            vec![from_row.clone()]
        } else {
            vec![join_row.clone()]
        }
    };
    let (templates, context) = (ex.templates.clone(), ex.owner.raw());
    let (expanded, uses, diagnostics, failures) =
        ex.bind(expression, &templates, &resolve, context, (&[], &[]));
    assert!(diagnostics.is_empty() && failures.is_empty());
    assert_eq!(uses.len(), 2);
    assert_eq!(uses[0].call, call);
    assert_eq!(uses[1].call, shifted);
    assert!(mandatory_field_equalities(&ex.ast, expanded).is_empty());
    assert!(uses.iter().all(|item| item.mandatory_equalities.is_empty()));
    let or = binary(&ex.ast, expanded);
    let Expr::UnaryExpr(right) = or.right else {
        panic!("a UnaryExpr")
    };
    assert!(or.operator == "or" && ex.ast.get(right).operator == "not");
}

/// tests/test_semantic_relationship_declarations.py::test_row_predicate_stays_inside_coalesce_and_conditional
#[test]
fn test_row_predicate_stays_inside_coalesce_and_conditional() {
    use pietto_ast::ast_nodes::{ConditionalExpr, LiteralExpr, NameOrDotted};
    let mut ex = example();
    let call = ex.call;
    let span = ex.ast.get(call).span.clone();
    let literal = |ast: &mut Ast, value| {
        Expr::LiteralExpr(ast.push(LiteralExpr {
            span: span.clone(),
            value,
        }))
    };
    let falsy = literal(&mut ex.ast, LiteralValue::Bool(false));
    let truthy = literal(&mut ex.ast, LiteralValue::Bool(true));
    let none = literal(&mut ex.ast, LiteralValue::None);
    let callee = forge::name(&mut ex.ast, span.clone(), "coalesce");
    let coalesce = ex.ast.push(CallExpr {
        span: span.clone(),
        callee: NameOrDotted::NameExpr(callee),
        arguments: vec![Expr::CallExpr(call), falsy],
        aggregate_order_by: Vec::new(),
        by: None,
    });
    let expression = Expr::ConditionalExpr(ex.ast.push(ConditionalExpr {
        span,
        when_true: Expr::CallExpr(coalesce),
        condition: truthy,
        when_false: none,
    }));
    let (from, shape) = (ex.first_occurrence(), ex.shape);
    let row = ex.row(from, shape);
    let resolve = move |_: &Ast, _: Id<NameExpr>| vec![row.clone()];
    let (templates, context) = (ex.templates.clone(), ex.owner.raw());
    let (expanded, uses, diagnostics, failures) =
        ex.bind(expression, &templates, &resolve, context, (&[], &[]));
    assert!(diagnostics.is_empty() && failures.is_empty() && uses.len() == 1);
    let ast = &ex.ast;
    let Expr::ConditionalExpr(expanded) = expanded else {
        panic!("a ConditionalExpr")
    };
    let Expr::CallExpr(when_true) = ast.get(expanded).when_true else {
        panic!("a CallExpr")
    };
    let NameOrDotted::NameExpr(callee) = ast.get(when_true).callee else {
        panic!("a NameExpr callee")
    };
    let literal_value = |expression: Expr| match expression {
        Expr::LiteralExpr(id) => ast.get(id).value.clone(),
        other => panic!("not a literal: {other:?}"),
    };
    assert_eq!(ast.get(callee).name, "coalesce");
    assert!(matches!(
        literal_value(ast.get(when_true).arguments[1]),
        LiteralValue::Bool(false)
    ));
    assert!(matches!(
        literal_value(ast.get(expanded).when_false),
        LiteralValue::None
    ));
}

/// tests/test_semantic_relationship_declarations.py::test_analyzer_binds_every_predicate_copy_inside_scalar_helper
///
/// Python's hand-built script (a one-parameter template `child.id > 0`, `def keep(value) = value and value`,
/// `ok = keep(ActiveParent(customers))`) from source text.
#[test]
fn test_analyzer_binds_every_predicate_copy_inside_scalar_helper() {
    let text = [
        SHAPE,
        SOURCE,
        "def keep(value: Bool | None) -> Bool | None: return value and value\n",
        "relationship ActiveParent(child: Customer):\n    child.id > 0\n",
        "query q:\n    from customers\n    select:\n        ok = keep(ActiveParent(customers))\n",
    ]
    .concat();
    let (ast, script, result) = forge::analyze(&text, PATH);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let Definition::SourceDef(source) = ast.get(script).definitions[1] else {
        panic!("a source")
    };
    let [first, second] = result.model.relationship_calls.as_slice() else {
        panic!("two relationship calls")
    };
    assert_eq!(
        first.arguments[0].occurrence,
        second.arguments[0].occurrence
    );
    let source = SourceDefOrTableDefOrQueryDef::SourceDef(source);
    assert!(first.arguments[0].relation == source && second.arguments[0].relation == source);
    assert_ne!(ast.get(first.call).span, ast.get(second.call).span);
    let normalized = result.script.expect("a normalized script");
    let query = forge::last_query(&ast, normalized);
    let expression = ast.get(ast.get(query).select_items[0]).expression;
    let and = binary(&ast, expression);
    assert!(
        matches!(and.left, Expr::ComparisonExpr(_)) && matches!(and.right, Expr::ComparisonExpr(_))
    );
    assert_eq!(
        result.model.expression_value_types[&expression]
            .resolved_type
            .name,
        "Bool"
    );
}

/// The normalizer's diagnostics messages of `query` appended to the example's declarations.
fn normalized_messages(shape: &str, query: &str) -> Vec<String> {
    let (mut ast, script) = forge::parse(&[shape, SOURCE, query].concat(), PATH);
    let (_, diagnostics) = normalize_query_names(&mut ast, script, &[], None);
    diagnostics.iter().map(|item| message(item)).collect()
}

/// tests/test_semantic_relationship_declarations.py::test_modern_let_resolves_relation_and_scalar_roles_and_normalizes_once
///
/// Python's hand-built `naming_declarations` (relation alias `parent`, scalar `flag` after the JOIN) from source text.
#[test]
fn test_modern_let_resolves_relation_and_scalar_roles_and_normalizes_once() {
    let text = [
        SHAPE,
        SOURCE,
        "query q:\n    from customers\n    let parent = customers\n    left join parent on parent.id == customers.parent_id\n    let flag = True\n    select:\n        id = customers.id\n",
    ]
    .concat();
    let (mut ast, script) = forge::parse(&text, PATH);
    let (normalized, diagnostics) = normalize_query_names(&mut ast, script, &[], None);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let query = ast.get(forge::last_query(&ast, normalized));
    let join = ast.get(query.join_clauses[0]);
    assert_eq!(join.target_relation_name, "customers");
    assert_eq!(join.target_binding_name, "parent");
    let let_clause = ast.get(query.let_clause.expect("a let clause"));
    let names: Vec<&str> = let_clause
        .bindings
        .iter()
        .map(|item| ast.get(*item).name.as_str())
        .collect();
    assert_eq!(names, ["flag"]);
    assert!(query.naming_declarations.is_empty());
    let (again, diagnostics) = normalize_query_names(&mut ast, normalized, &[], None);
    assert!(diagnostics.is_empty());
    let encode =
        |id: Id<Script>| pietto_ast::codec::encode_document(&ast, Some(id.raw())).expect("encodes");
    assert_eq!(encode(again), encode(normalized));
}

/// tests/test_semantic_relationship_declarations.py::test_modern_let_refuses_relation_scalar_ambiguity
#[test]
fn test_modern_let_refuses_relation_scalar_ambiguity() {
    let messages = normalized_messages(
        &[SHAPE, "    customers: Int\n"].concat(),
        "query q:\n    from customers\n    let buyer = customers\n    select:\n        id = customers.id\n",
    );
    assert!(
        messages
            .iter()
            .any(|item| item.contains("Ambiguous relation or scalar name: customers")),
        "{messages:?}"
    );
}

/// tests/test_semantic_relationship_declarations.py::test_modern_let_cannot_read_future_join_input
#[test]
fn test_modern_let_cannot_read_future_join_input() {
    let messages = normalized_messages(
        SHAPE,
        "query q:\n    from customers\n    let id_copy = parent.id\n    let parent = customers\n    left join parent on parent.id == customers.parent_id\n    select:\n        id = customers.id\n",
    );
    assert!(
        messages.iter().any(|item| item
            .contains("A row-value let must follow FROM and every JOIN and precede WHERE")),
        "{messages:?}"
    );
}

/// tests/test_semantic_relationship_declarations.py::test_row_predicate_binds_an_unused_parameter
#[test]
fn test_row_predicate_binds_an_unused_parameter() {
    let mut ex = example();
    let call = ex.call;
    let span = ex.ast.get(call).span.clone();
    let literal = ex.ast.push(pietto_ast::ast_nodes::LiteralExpr {
        span,
        value: LiteralValue::Bool(true),
    });
    let declaration = replaced(&mut ex.ast, ex.templates[0].declaration, |node| {
        node.body = Expr::LiteralExpr(literal);
    });
    let template = Arc::new(RelationshipTemplateInfo {
        declaration,
        ..(*ex.templates[0]).clone()
    });
    let (from, shape) = (ex.first_occurrence(), ex.shape);
    let row = ex.row(from, shape);
    let resolve = move |ast: &Ast, argument: Id<NameExpr>| {
        if ast.get(argument).name == "customers" {
            vec![row.clone()]
        } else {
            Vec::new()
        }
    };
    let context = ex.on_clause();
    let (expanded, uses, diagnostics, failures) = ex.bind(
        Expr::CallExpr(call),
        &[template],
        &resolve,
        context,
        (&[], &[]),
    );
    assert!(expanded == Expr::CallExpr(call) && uses.is_empty());
    let [failure] = failures.as_slice() else {
        panic!("one failure")
    };
    assert!(failure.call == call && Expr::CallExpr(failure.expression) == expanded);
    assert!(Arc::ptr_eq(&failure.diagnostics[0], &diagnostics[0]));
    assert_eq!(diagnostics.len(), 1);
    assert!(message(&diagnostics[0]).contains("parameter parent"));
}

/// tests/test_semantic_relationship_declarations.py::test_selected_row_predicate_produces_no_required_equality_proof
#[test]
fn test_selected_row_predicate_produces_no_required_equality_proof() {
    let mut ex = example();
    let call = ex.call;
    let span = ex.ast.get(call).span.clone();
    let context = ex.ast.push(SelectItem {
        span,
        alias: Some("matches".into()),
        expression: Expr::CallExpr(call),
    });
    let (from, shape) = (ex.first_occurrence(), ex.shape);
    let row = ex.row(from, shape);
    let resolve = move |_: &Ast, _: Id<NameExpr>| vec![row.clone()];
    let templates = ex.templates.clone();
    let (_, uses, diagnostics, failures) = ex.bind(
        Expr::CallExpr(call),
        &templates,
        &resolve,
        context.raw(),
        (&[], &[]),
    );
    assert!(diagnostics.is_empty() && failures.is_empty() && uses.len() == 1);
    assert!(uses[0].mandatory_equalities.is_empty());
}

/// tests/test_semantic_relationship_declarations.py::test_row_predicate_refuses_an_ambiguous_scalar_interpretation
#[test]
fn test_row_predicate_refuses_an_ambiguous_scalar_interpretation() {
    let mut ex = example();
    let (from, shape) = (ex.first_occurrence(), ex.shape);
    let row = ex.row(from, shape);
    let resolve = move |_: &Ast, _: Id<NameExpr>| vec![row.clone()];
    let (call, templates, context) = (ex.call, ex.templates.clone(), ex.owner.raw());
    let (expanded, uses, diagnostics, failures) = ex.bind(
        Expr::CallExpr(call),
        &templates,
        &resolve,
        context,
        (&["ActiveParent"], &["customers", "parent"]),
    );
    assert!(expanded == Expr::CallExpr(call) && uses.is_empty());
    let [failure] = failures.as_slice() else {
        panic!("one failure")
    };
    assert!(failure.call == call && Expr::CallExpr(failure.expression) == expanded);
    assert!(Arc::ptr_eq(&failure.diagnostics[0], &diagnostics[0]));
    assert_eq!(diagnostics.len(), 1);
    assert!(message(&diagnostics[0]).contains("Ambiguous scalar or relationship call"));
}

const MODERN_INPUTS: &str = "shape Item:\n    id: Int\n    owner_id: Int\n    item_key = unique(id)\nshape Owner:\n    id: Int\n    status: Text | None\n    owner_key = unique(id)\nsource items: Item = postgres.table(\"shop.items\")\nsource owners: Owner = postgres.table(\"shop.owners\")\nrelationship ActiveOwner(item: Item, owner: Owner):\n    item.owner_id == owner.id and owner.status == \"active\"\n";

/// The refusals of `join_fanout_proofs(query, model.relation_joins[query], ..., let_expressions={},
/// relationship_calls=(call,))` of the analyzed `result` query.
fn fanout_codes(
    ast: &Ast,
    model: &pietto_semantic::semantic::model::SemanticModel,
    query: &TableDefOrQueryDef,
    call: Arc<RelationshipCallInfo>,
) -> Vec<String> {
    let proofs = join_fanout_proofs(
        ast,
        query,
        &model.relation_joins[query],
        &model.type_symbols,
        &model.source_row_schemas,
        &model.relation_row_schemas,
        &indexmap::IndexMap::new(),
        &model.type_expansions,
        &[call],
        |proofs, _| proofs,
    );
    let refusals: Vec<_> = proofs
        .into_iter()
        .filter_map(|(_, proof)| proof.err())
        .collect();
    codes(&refusals)
}

/// `_modern_predicate_result(_MODERN_PREDICATE_INPUTS + query)` and its `result` query.
fn modern(
    query: &str,
) -> (
    Ast,
    Arc<pietto_semantic::semantic::model::SemanticResult>,
    Id<QueryDef>,
) {
    let (ast, _, result) =
        forge::analyze(&[MODERN_INPUTS, query].concat(), "modern-predicates.pietto");
    let Definition::QueryDef(query) = result.model.relation_symbols["result"] else {
        panic!("a query")
    };
    (ast, result, query)
}

/// tests/test_semantic_relationship_declarations.py::test_predicate_key_proof_rejects_same_bytes_foreign_input_occurrence
#[test]
fn test_predicate_key_proof_rejects_same_bytes_foreign_input_occurrence() {
    let (mut ast, result, query) = modern(
        "query result:\n    from items\n    let buyer = owners\n    cross join buyer\n    where ActiveOwner(items, buyer)\n    select:\n        n = count(items.id)\n",
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let [call] = result.model.relationship_calls.as_slice() else {
        panic!("one call")
    };
    let join = ast.get(query).join_clauses[0];
    let foreign_join = replaced(&mut ast, join, |_| {});
    let mut argument = (*call.arguments[1]).clone();
    argument.occurrence = foreign_join.raw();
    let foreign = Arc::new(RelationshipCallInfo {
        arguments: vec![call.arguments[0].clone(), Arc::new(argument)],
        ..(**call).clone()
    });
    let owner = TableDefOrQueryDef::QueryDef(query);
    assert_eq!(
        fanout_codes(&ast, &result.model, &owner, foreign),
        ["PIE-S2381"]
    );
}

/// tests/test_semantic_relationship_declarations.py::test_predicate_key_proof_requires_its_own_exact_context_and_expansion
#[test]
fn test_predicate_key_proof_requires_its_own_exact_context_and_expansion() {
    for foreign in ["context", "handwritten_equality"] {
        let (mut ast, result, query) = modern(
            "relationship Accept(item: Item, owner: Owner):\n    True\nquery result:\n    from items\n    let buyer = owners\n    cross join buyer\n    where Accept(items, buyer) and (items.owner_id == buyer.id or items.id > 0)\n    select:\n        n = count(items.id)\n",
        );
        assert_eq!(codes(&result.diagnostics), ["PIE-S2381"]);
        let where_ = ast.get(query).where_clause.expect("a WHERE");
        let and = binary(&ast, ast.get(where_).expression);
        let Expr::ComparisonExpr(equality) = binary(&ast, and.right).left else {
            panic!("a comparison")
        };
        let [call] = result.model.relationship_calls.as_slice() else {
            panic!("one call")
        };
        let mut forged = RelationshipCallInfo {
            mandatory_equalities: vec![equality],
            ..(**call).clone()
        };
        if foreign == "context" {
            forged.context = replaced(&mut ast, where_, |_| {}).raw();
        }
        let owner = TableDefOrQueryDef::QueryDef(query);
        assert_eq!(
            fanout_codes(&ast, &result.model, &owner, Arc::new(forged)),
            ["PIE-S2381"],
            "{foreign}"
        );
    }
}

/// tests/test_semantic_relationship_declarations.py::test_failed_row_predicate_arity_retains_exact_failure
#[test]
fn test_failed_row_predicate_arity_retains_exact_failure() {
    let mut ex = example();
    let call = replaced(&mut ex.ast, ex.call, |node| node.arguments.truncate(1));
    let (from, shape) = (ex.first_occurrence(), ex.shape);
    let row = ex.row(from, shape);
    let resolve = move |_: &Ast, _: Id<NameExpr>| vec![row.clone()];
    let (templates, context) = (ex.templates.clone(), ex.owner.raw());
    let (expanded, uses, diagnostics, failures) = ex.bind(
        Expr::CallExpr(call),
        &templates,
        &resolve,
        context,
        (&[], &[]),
    );
    assert!(uses.is_empty() && expanded == Expr::CallExpr(call));
    let (line, column) = ex.call_location();
    assert_eq!(
        located(&diagnostics),
        [(
            "PIE-S2604".to_owned(),
            "Invalid arguments for relationship ActiveParent: expected 2, got 1".to_owned(),
            line,
            column,
        )]
    );
    let [failure] = failures.as_slice() else {
        panic!("one failure")
    };
    assert!(failure.call == call && Expr::CallExpr(failure.expression) == expanded);
    assert!(
        failure.diagnostics.len() == 1 && Arc::ptr_eq(&failure.diagnostics[0], &diagnostics[0])
    );
}

/// tests/test_semantic_relationship_declarations.py::test_failed_predicate_same_name_and_span_keeps_both_occurrences
#[test]
fn test_failed_predicate_same_name_and_span_keeps_both_occurrences() {
    let mut ex = example();
    let first = ex.call;
    let second = replaced(&mut ex.ast, first, |_| {});
    let span = ex.ast.get(first).span.clone();
    let expression = Expr::BinaryExpr(ex.ast.push(BinaryExpr {
        span,
        left: Expr::CallExpr(first),
        operator: "and".into(),
        right: Expr::CallExpr(second),
    }));
    let resolve = |_: &Ast, _: Id<NameExpr>| Vec::new();
    let (templates, context) = (ex.templates.clone(), ex.owner.raw());
    let (expanded, uses, diagnostics, failures) =
        ex.bind(expression, &templates, &resolve, context, (&[], &[]));
    assert!(expanded == expression && uses.is_empty() && failures.len() == 2);
    // Each parameter's error sits at its own argument (Python's hand-built nodes all sit at 1:1).
    let at = |index: usize| {
        let argument = ex.ast.get(first).arguments[index].raw();
        let span = ex.ast.node(argument).span().expect("a Node");
        (i64::from(span.line), i64::from(span.column))
    };
    let row = |parameter: &str, (line, column): (i64, i64)| {
        (
            "PIE-S2604".to_owned(),
            format!("Unavailable row argument for relationship ActiveParent parameter {parameter}"),
            line,
            column,
        )
    };
    // Two equal-looking calls keep both of their own parameter errors.
    assert_eq!(
        located(&diagnostics),
        [
            row("child", at(0)),
            row("parent", at(1)),
            row("child", at(0)),
            row("parent", at(1))
        ]
    );
    assert!(failures[0].call == first && failures[0].expression == first);
    assert!(failures[1].call == second && failures[1].expression == second);
    assert_failures_retain(&failures, &diagnostics);
}

#[test]
fn test_composed_relationship_preserves_argument_order_and_required_occurrences() {
    let text = [
        SHAPE,
        SOURCE,
        "relationship ActiveParent(child: Customer, parent: Customer):\n    owns(parent, child) and (owns(child, parent) or owns(parent, parent))\n",
        "relationship owns(x: Customer, y: Customer): y.parent_id == x.id\n",
        OWNER,
    ]
    .concat();
    let (ast, _, result) = forge::analyze(&text, PATH);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let query = ast.get(forge::last_query(
        &ast,
        result.script.expect("normalized script"),
    ));
    let [call] = result.model.relationship_calls.as_slice() else {
        panic!("one outer call")
    };
    assert_eq!(call.arguments[0].occurrence, query.from_clause.raw());
    assert_eq!(call.arguments[1].occurrence, query.join_clauses[0].raw());
    let [required] = call.mandatory_equalities.as_slice() else {
        panic!("only the first equality is mandatory")
    };
    let parts = |expression: Expr| match expression {
        Expr::DottedNameExpr(id) => ast.get(id).parts.clone(),
        _ => panic!("a field read"),
    };
    assert_eq!(parts(ast.get(*required).left), ["customers", "parent_id"]);
    assert_eq!(parts(ast.get(*required).right), ["parent", "id"]);
    let or = binary(&ast, binary(&ast, call.expanded).right);
    assert_ne!(or.left, or.right);
    let Expr::ComparisonExpr(repeated) = or.right else {
        panic!("an equality")
    };
    assert_eq!(parts(ast.get(repeated).left), ["parent", "parent_id"]);
    assert_eq!(parts(ast.get(repeated).right), ["parent", "id"]);
}
