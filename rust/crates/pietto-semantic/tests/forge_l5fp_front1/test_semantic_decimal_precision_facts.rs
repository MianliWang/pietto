//! `tests/test_semantic_decimal_precision_facts.py` (base `c32efdd`): the private decimal
//! precision/scale carriers. Object-model rows are type-enforced: the maps are `IndexMap`s
//! behind a shared `Arc<SemanticModel>` (Python's `MappingProxyType`), `ResolvedType` has no
//! `precision`/`scale` field, and the model's fields and `*_for` accessors exist at compile time
//! (Python's `fields(SemanticModel)` / `dir(SemanticModel)`).

use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, Script, ShapeItem, TypeExpr};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::decimal_types::DecimalType;
use pietto_semantic::semantic::model::{DecimalPrecisionScale, SemanticResult, TypeKind};
use std::sync::Arc;

const BASE_SOURCE: &str = "type Money = Decimal(12, 2)\nshape Order:\n    price: Decimal(12, 2)\n    \
                           tax: Decimal(10, 4)\n    amount: Int\n    score: Float\n    money: Money\n    \
                           status: Text\nsource orders: Order = postgres.table(\"orders\")\n";

const BASE_SHAPE: &str = "shape Order:\n    price: Decimal(12, 2)\n    tax: Decimal(10, 4)\n    amount: Int\n    score: Float\n";

fn scale(precision: i64, scale: i64) -> Option<Arc<DecimalPrecisionScale>> {
    Some(Arc::new(DecimalPrecisionScale { precision, scale }))
}

/// `_parse` + `analyze`, without an error diagnostic.
fn compile(source: &str, path: Option<&str>) -> (Ast, Id<Script>, Arc<SemanticResult>) {
    let path = path.map(pyvalue::PyStr::from);
    let parsed = pietto_syntax::parser_api::parse_source(
        source,
        path.as_ref().map(pietto_diag::errors::StrOrPath::Str),
    );
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let result = analyze(&mut ast, script, None);
    assert!(
        result
            .diagnostics
            .iter()
            .all(|d| d.severity != pietto_diag::errors::Severity::Error),
        "{:?}",
        result.diagnostics
    );
    (ast, script, result)
}

/// `_shape_fields(script, name)`: field name -> its type expression.
fn shape_fields(ast: &Ast, script: Id<Script>, name: &str) -> Vec<(String, Id<TypeExpr>)> {
    for definition in &ast.get(script).definitions {
        if let Definition::ShapeDef(shape) = definition
            && ast.get(*shape).name == name
        {
            return (ast.get(*shape).items.iter())
                .filter_map(|item| match item {
                    ShapeItem::FieldDef(field) => {
                        Some((ast.get(*field).name.clone(), ast.get(*field).type_expr))
                    }
                    _ => None,
                })
                .collect();
        }
    }
    panic!("no shape {name}")
}

fn field(fields: &[(String, Id<TypeExpr>)], name: &str) -> Id<TypeExpr> {
    fields.iter().find(|(n, _)| n == name).expect("a field").1
}

/// `_select_expression(relation, name)` of the table or query named `relation`.
fn select_expression(ast: &Ast, script: Id<Script>, relation: &str, name: &str) -> Expr {
    let items = (ast.get(script).definitions.iter())
        .find_map(|definition| match definition {
            Definition::TableDef(t) if ast.get(*t).name == relation => {
                Some(ast.get(*t).select_items.clone())
            }
            Definition::QueryDef(q) if ast.get(*q).name == relation => {
                Some(ast.get(*q).select_items.clone())
            }
            _ => None,
        })
        .expect("a relation");
    for item in items {
        let item = ast.get(item);
        if item.alias.as_deref() == Some(name) {
            return item.expression;
        }
        if item.alias.is_none()
            && let Expr::NameExpr(id) = item.expression
            && ast.get(id).name == name
        {
            return item.expression;
        }
    }
    panic!("no output {name}")
}

/// tests/test_semantic_decimal_precision_facts.py::test_decimal_precision_scale_facts_are_stored_for_supported_type_sites
#[test]
fn test_decimal_precision_scale_facts_are_stored_for_supported_type_sites() {
    let (ast, script, result) = compile(
        "type Money = Decimal(12, 2)\nconstraint valid(amount: Decimal(38, 38)) -> Bool:\n    return True\n\
         derive keep(amount: Decimal(1, 0) | None) -> Decimal(10, 2) | None:\n    return amount\n\
         shape Product:\n    price: Decimal(12, 2)\n    plain: Decimal\n    empty: Decimal()\n",
        None,
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let mut sites = Vec::new();
    for definition in &ast.get(script).definitions {
        match definition {
            Definition::TypeDef(t) if ast.get(*t).name == "Money" => {
                sites.push((ast.get(*t).base, scale(12, 2)))
            }
            Definition::ConstraintDef(c) if ast.get(*c).name == "valid" => {
                sites.push((ast.get(ast.get(*c).parameters[0]).r#type, scale(38, 38)));
            }
            Definition::DeriveDef(d) if ast.get(*d).name == "keep" => {
                sites.push((ast.get(ast.get(*d).parameters[0]).r#type, scale(1, 0)));
                sites.push((ast.get(*d).return_type, scale(10, 2)));
            }
            _ => (),
        }
    }
    let fields = shape_fields(&ast, script, "Product");
    sites.push((field(&fields, "price"), scale(12, 2)));
    assert_eq!(sites.len(), 5);
    let model = &result.model;
    for (type_expr, fact) in sites {
        assert_eq!(model.decimal_precision_scale_for(type_expr), fact);
        let resolved = &model.type_resolutions[&type_expr];
        assert_eq!(resolved.name, "Decimal");
        assert_eq!(resolved.kind, TypeKind::Builtin);
    }
    assert_eq!(
        model.decimal_precision_scale_for(field(&fields, "plain")),
        None
    );
    assert_eq!(
        model.decimal_precision_scale_for(field(&fields, "empty")),
        None
    );
}

/// tests/test_semantic_decimal_precision_facts.py::test_private_expression_fact_carrier_records_direct_decimal_field_refs
#[test]
fn test_private_expression_fact_carrier_records_direct_decimal_field_refs() {
    let source = format!(
        "{BASE_SOURCE}table projected:\n    from orders\n    select:\n        price\n        \
         qualified_tax = orders.tax\nquery downstream:\n    from projected\n    select:\n        price\n        \
         qualified_tax\n"
    );
    let (ast, script, result) = compile(&source, Some("phase42_expr_fact.pietto"));
    let model = &result.model;
    let projected_price = select_expression(&ast, script, "projected", "price");
    let projected_tax = select_expression(&ast, script, "projected", "qualified_tax");
    let downstream_price = select_expression(&ast, script, "downstream", "price");
    let downstream_tax = select_expression(&ast, script, "downstream", "qualified_tax");
    assert!(matches!(projected_price, Expr::NameExpr(_)));
    assert!(matches!(projected_tax, Expr::DottedNameExpr(_)));
    assert!(matches!(downstream_price, Expr::NameExpr(_)));
    assert!(matches!(downstream_tax, Expr::NameExpr(_)));
    for expression in [projected_price, downstream_price] {
        assert_eq!(
            model.decimal_type_for(expression),
            Some(DecimalType {
                precision: 12,
                scale: 2
            })
        );
    }
    for expression in [projected_tax, downstream_tax] {
        assert_eq!(
            model.decimal_type_for(expression),
            Some(DecimalType {
                precision: 10,
                scale: 4
            })
        );
    }
}

/// tests/test_semantic_decimal_precision_facts.py::test_decimal_precision_carriers_remain_private_and_non_public
#[test]
fn test_decimal_precision_carriers_remain_private_and_non_public() {
    let source = format!(
        "{BASE_SHAPE}source orders: Order = postgres.table(\"orders\")\ntable projected:\n    from orders\n    \
         select:\n        price\n"
    );
    let (ast, script, result) = compile(&source, Some("phase42_decimal_fusion.pietto"));
    let model = &result.model;
    let fields = shape_fields(&ast, script, "Order");
    let price = select_expression(&ast, script, "projected", "price");
    assert!(matches!(price, Expr::NameExpr(_)));
    assert_eq!(
        model.decimal_precision_scale_for(field(&fields, "price")),
        scale(12, 2)
    );
    assert_eq!(
        model.decimal_precision_scale_for(field(&fields, "tax")),
        scale(10, 4)
    );
    // `hasattr(type_expr, "name")`: every key is a type expression (`Id<TypeExpr>`), type-enforced.
    assert!(!model.decimal_precision_scales.is_empty());
    assert_eq!(
        model.decimal_type_for(price),
        Some(DecimalType {
            precision: 12,
            scale: 2
        })
    );
}
