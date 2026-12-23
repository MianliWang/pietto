//! Ports of the JOIN-let name rules of `tests/test_semantic_let_scopes.py` (l5tsem3):
//! `analyze_relation_let_bindings` on a single-file JOIN query with and without its
//! JOIN row, `join_reserved_let_names` and `admitted_relation_let_expressions`, on
//! hand-made input rows as the Python tests built them.

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Id, QueryDef, Script, SourceDef};
use pietto_diag::errors::{Diagnostic, StrOrPath};
use pietto_semantic::semantic::let_bindings::{
    DerivedRelation, RelationDefinition, RelationInputSchemas, admitted_relation_let_expressions,
    analyze_relation_let_bindings, join_reserved_let_names,
};
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, RowField, RowSchema, TypeKind,
};
use pietto_semantic::semantic::modern_inputs::normalize_query_names;
use pyvalue::PyStr;

const JOIN_LET_SOURCE: &str = "shape Order:
    id: Int
    customer_id: Int | None
shape Customer:
    id: Int
    name: Text
shape Region:
    id: Int
    label: Text
source orders: Order = postgres.table(\"orders\")
source customers: Customer = postgres.table(\"customers\")
source regions: Region = postgres.table(\"regions\")
query joined:
    from orders
    let customer = customers
    left join customer on orders.customer_id == customer.id
    let name = 1
    let id = 2
    let customer = 3
    let customers = 4
    let region = 5
    let regions = 6
    let lost = 7
    let label = 8
    let total = 9
    where any(customer.id == region.id for region in regions) and not any(orders.customer_id == lost.id for lost in customers)
    select:
        order_id = orders.id
";

type Fact = (String, String, i64, i64);

fn facts(diagnostics: &[Arc<Diagnostic>]) -> Vec<Fact> {
    diagnostics
        .iter()
        .map(|d| {
            let message = d.message.as_str().expect("a str message").to_owned();
            (d.code.clone(), message, d.location.line, d.location.column)
        })
        .collect()
}

fn fact(code: &str, message: &str, line: i64, column: i64) -> Fact {
    (code.to_owned(), message.to_owned(), line, column)
}

/// JOIN_LET_SOURCE with its names resolved: the value `let` named like the JOIN input
/// is a duplicate query local name and stays a value binding; the names bound only
/// inside `any(...)` are no query local names.
fn join_let_script() -> (Ast, Id<SourceDef>, Id<QueryDef>, Vec<Definition>) {
    let path = PyStr::from("join-lets.pietto");
    let parsed =
        pietto_syntax::parser_api::parse_source(JOIN_LET_SOURCE, Some(StrOrPath::Str(&path)));
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script: Id<Script> = parsed.ast.expect("a script");
    let (script, naming) = normalize_query_names(&mut ast, script, &[], None);
    assert_eq!(
        facts(&naming),
        [fact(
            "PIE-S2604",
            "Duplicate query local name: customer",
            19,
            5
        )]
    );
    let definitions = ast.get(script).definitions.clone();
    let n = definitions.len();
    let Definition::SourceDef(orders) = definitions[n - 4] else {
        panic!("not the orders source")
    };
    let Definition::QueryDef(query) = definitions[n - 1] else {
        panic!("not the joined query")
    };
    (ast, orders, query, definitions)
}

fn join_let_row(fields: &[(&str, &str)], joined: bool) -> Arc<RowSchema> {
    Arc::new(RowSchema {
        fields: fields
            .iter()
            .map(|&(name, type_name)| {
                let field = RowField {
                    name: name.to_owned(),
                    resolved_type: Arc::new(ResolvedType {
                        name: type_name.to_owned(),
                        kind: TypeKind::Builtin,
                        definition: None,
                    }),
                    nullability: EffectiveNullability::NonNull,
                    definition: None,
                    elements: None,
                    digits: Default::default(),
                };
                (name.to_owned(), Arc::new(field))
            })
            .collect(),
        is_unknown: false,
        joined,
    })
}

fn join_let_analysis(joined: bool) -> (Vec<String>, Vec<Fact>, BTreeSet<String>) {
    let (ast, orders, query, definitions) = join_let_script();
    let definition = DerivedRelation::QueryDef(query);
    // The tail row: FROM and the LEFT JOIN binding; an `any` row is not in it.
    let tail_row = join_let_row(
        &[
            ("orders.id", "Int"),
            ("orders.customer_id", "Int"),
            ("customer.id", "Int"),
            ("customer.name", "Text"),
        ],
        true,
    );
    let reserved = join_reserved_let_names(&ast, &definition, &[]);
    let from_resolutions = IndexMap::from([(
        ast.get(query).from_clause,
        RelationDefinition::SourceDef(orders),
    )]);
    let source_row_schemas = IndexMap::from([(
        orders,
        join_let_row(&[("id", "Int"), ("customer_id", "Int")], false),
    )]);
    let joined_inputs = IndexMap::from([(definition.clone(), tail_row)]);
    let reserved_let_names = IndexMap::from([(definition.clone(), reserved.clone())]);
    let (scopes, _, diagnostics) = analyze_relation_let_bindings(
        &ast,
        &definitions,
        &from_resolutions,
        &source_row_schemas,
        &RelationInputSchemas::Dict(IndexMap::new()),
        false,
        None,
        joined.then_some(&joined_inputs),
        joined.then_some(&reserved_let_names),
        None,
        &[],
    );
    let admitted = scopes[&definition].value_types.keys().cloned().collect();
    (admitted, facts(&diagnostics), reserved)
}

/// tests/test_semantic_let_scopes.py::test_join_let_names_cannot_shadow_a_visible_field_binding_or_relation
#[test]
fn join_let_names_cannot_shadow_a_visible_field_binding_or_relation() {
    let (admitted, diagnostics, reserved) = join_let_analysis(true);
    assert_eq!(
        reserved,
        BTreeSet::from(["orders", "customer", "customers"].map(str::to_owned))
    );
    // `region`, `lost` and `regions` are bound only inside `any(...)`, and `label` is a
    // field of an `any` row only, so they stay free.
    assert_eq!(admitted, ["region", "regions", "lost", "label", "total"]);
    assert_eq!(
        diagnostics,
        [
            fact(
                "PIE-S2329",
                "Let binding cannot shadow input field: name",
                17,
                5
            ),
            fact(
                "PIE-S2329",
                "Let binding cannot shadow input field: id",
                18,
                5
            ),
            fact(
                "PIE-S2329",
                "Let binding cannot shadow input relation: customer",
                19,
                5
            ),
            fact(
                "PIE-S2329",
                "Let binding cannot shadow input relation: customers",
                20,
                5
            ),
        ]
    );
}

/// tests/test_semantic_let_scopes.py::test_join_let_names_keep_the_from_input_rules_without_the_join_keywords
#[test]
fn join_let_names_keep_the_from_input_rules_without_the_join_keywords() {
    let (admitted, diagnostics, _) = join_let_analysis(false);
    assert_eq!(
        admitted,
        [
            "name",
            "customer",
            "customers",
            "region",
            "regions",
            "lost",
            "label",
            "total"
        ]
    );
    assert_eq!(
        diagnostics,
        [fact(
            "PIE-S2329",
            "Let binding cannot shadow input field: id",
            18,
            5
        )]
    );
}

/// tests/test_semantic_let_scopes.py::test_admitted_join_lets_leave_out_the_reserved_names
#[test]
fn admitted_join_lets_leave_out_the_reserved_names() {
    let (ast, _, query, _) = join_let_script();
    let definition = DerivedRelation::QueryDef(query);
    let tail_row = join_let_row(&[("customer.name", "Text")], true);
    let reserved = join_reserved_let_names(&ast, &definition, &[]);
    let names = |reserved: &BTreeSet<String>| -> Vec<String> {
        admitted_relation_let_expressions(&ast, &definition, &tail_row, reserved)
            .into_keys()
            .collect()
    };
    assert_eq!(
        names(&reserved),
        ["id", "region", "regions", "lost", "label", "total"]
    );
    assert_eq!(
        names(&BTreeSet::new()),
        [
            "id",
            "customer",
            "customers",
            "region",
            "regions",
            "lost",
            "label",
            "total"
        ]
    );
}
