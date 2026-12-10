use pietto_ast::ast_nodes::{
    AstErrorKind, AuthoredJoinKind, Definition, JoinClause, ModuleDeclarationKind,
    SetOperationBody, SetRelationDef,
};

use crate::forge_l5fp_front1::cases::{ON_LAYOUTS, SET_SOURCE};
use crate::forge_l5fp_front1::common::{assert_ast_err, layout_free, parsed, script, span};

/// tests/test_parser_join_set.py::test_corrupt_set_body_and_omitted_quantifier_spans_are_rejected
///
/// `replace(body, operands=("lhs",))` (a `str` operand) is type-enforced: `operands` is a
/// `Vec<Id<SetOperand>>`. `replace(relation, kind="query")` (a `str`, not the enum) is the same
/// refusal as any member other than TABLE or QUERY, which the Rust field can hold.
#[test]
fn test_corrupt_set_body_and_omitted_quantifier_spans_are_rejected() {
    let mut result = parsed(SET_SOURCE, None);
    let Some(Definition::SetRelationDef(relation)) = script(&result).definitions.last().copied()
    else {
        panic!("a set relation last");
    };
    let relation: SetRelationDef = result.nodes.get(relation).clone();
    let body: SetOperationBody = result.nodes.get(relation.body).clone();
    assert!(body.quantifier_span.is_some());
    assert_ast_err(
        result.nodes.push_checked(SetOperationBody {
            quantifier: None,
            ..body
        }),
        AstErrorKind::ValueError,
        "omitted",
    );
    for kind in ModuleDeclarationKind::ALL {
        let forged = result.nodes.push_checked(SetRelationDef {
            kind: *kind,
            ..relation.clone()
        });
        if matches!(
            kind,
            ModuleDeclarationKind::Table | ModuleDeclarationKind::Query
        ) {
            forged.expect("TABLE and QUERY are set relation kinds");
        } else {
            assert_ast_err(forged, AstErrorKind::TypeError, "declaration kind");
        }
    }
}

/// tests/test_parser_join_set.py::test_parenthesized_on_layouts_preserve_the_same_ast
#[test]
fn test_parenthesized_on_layouts_preserve_the_same_ast() {
    for (kind, short, long) in ON_LAYOUTS {
        let (short, long) = (parsed(short, None), parsed(long, None));
        assert_eq!(layout_free(&short), layout_free(&long), "{kind}");
    }
}

/// tests/test_parser_join_set.py::test_asof_stays_a_name_and_an_asof_marker_needs_a_named_input
#[test]
fn test_asof_stays_a_name_and_an_asof_marker_needs_a_named_input() {
    let mut result = parsed(
        "query asof:\n    from asof\n    select asof = asof.asof\n",
        Some("n.pietto"),
    );
    assert_ast_err(
        result.nodes.push_checked(JoinClause {
            span: span("x", 1, 1, 1, 2),
            kind: AuthoredJoinKind::Left,
            target_relation_name: "p".to_owned(),
            target_binding_name: "p".to_owned(),
            source_binding_name: None,
            traversal_steps: Vec::new(),
            on_clause: None,
            target_binding_span: None,
            uses_named_input: false,
            asof: true,
        }),
        AstErrorKind::TypeError,
        "asof JOIN marker",
    );
}
