use pietto_ast::ast_nodes::{FieldValue, Span};

use crate::forge_l5fp_front1::cases::{APPROVED_FORMS, LAYOUT_EQUIVALENT_FORMS};
use crate::forge_l5fp_front1::common::{layout_free, parsed};

/// tests/test_parser_relations.py::test_approved_forms_build_copyable_nodes_with_nested_trimmed_spans
#[test]
fn test_approved_forms_build_copyable_nodes_with_nested_trimmed_spans() {
    for (id, source) in APPROVED_FORMS {
        let mut result = parsed(source, Some("approved.pietto"));
        let chars: Vec<char> = source.chars().collect();
        let lines: Vec<usize> = source
            .split('\n')
            .map(|line| line.chars().count())
            .collect();
        let offset = |line: u32, column: u32| {
            lines[..line as usize - 1]
                .iter()
                .map(|item| item + 1)
                .sum::<usize>()
                + column as usize
                - 1
        };
        let root = result.ast.expect("an AST").raw();
        let mut pending: Vec<(FieldValue, Option<Span>)> = vec![(FieldValue::Node(root), None)];
        let mut spanned = Vec::new();
        while let Some((value, parent)) = pending.pop() {
            match value {
                FieldValue::Leaf => {}
                FieldValue::Tuple(items) => {
                    pending.extend(items.into_iter().map(|item| (item, parent.clone())));
                }
                FieldValue::Node(raw) => {
                    let mut parent = parent;
                    if let Some(span) = result.nodes.node(raw).span() {
                        spanned.push(raw);
                        let name = result.nodes.kind(raw).name();
                        assert_eq!(
                            span.path.as_deref().and_then(|p| p.as_str()),
                            Some("approved.pietto")
                        );
                        let text: String = chars[offset(span.line, span.column)
                            ..offset(span.end_line, span.end_column)]
                            .iter()
                            .collect();
                        assert!(
                            !text.is_empty() && text == text.trim(),
                            "{id}: {name} {text:?}"
                        );
                        if let Some(outer) = &parent {
                            assert!(
                                (outer.line, outer.column) <= (span.line, span.column),
                                "{id}: {name}"
                            );
                            assert!(
                                (span.end_line, span.end_column)
                                    <= (outer.end_line, outer.end_column),
                                "{id}: {name}"
                            );
                        }
                        parent = Some(span.clone());
                    }
                    let fields = result.nodes.fields(raw);
                    pending.extend(fields.into_iter().map(|(_, item)| (item, parent.clone())));
                }
            }
        }
        // `type(replace(value)) is type(value) and replace(value) == value`.
        for raw in spanned {
            let copy = result
                .nodes
                .replace_children(raw, &mut |_, child| child)
                .expect("a node copies through its own __post_init__");
            assert_eq!(result.nodes.kind(copy), result.nodes.kind(raw));
            assert_eq!(
                format!("{:?}", result.nodes.node(copy)),
                format!("{:?}", result.nodes.node(raw))
            );
        }
    }
}

/// tests/test_parser_relations.py::test_python_style_layouts_build_the_long_form_ast
#[test]
fn test_python_style_layouts_build_the_long_form_ast() {
    for (case, short, long) in LAYOUT_EQUIVALENT_FORMS {
        let (short, long) = (parsed(short, None), parsed(long, None));
        assert_eq!(layout_free(&short), layout_free(&long), "{case}");
    }
}
