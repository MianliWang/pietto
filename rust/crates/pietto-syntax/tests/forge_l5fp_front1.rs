//! Forged-input ports of lane l5fp-front1 (L5-FORGE-INDEX §4) whose refusal or property sits in
//! the parser or the AST constructors: one submodule per Python test file, each test's first doc
//! line naming its Python test. Nodes come from the test's own source text through
//! `parse_source`, then are rebuilt as `dataclasses.replace` does (`Ast::push_checked` runs the
//! class's `__post_init__`). Object-model rows (frozen, slots, a wrong Python type) are
//! type-enforced in Rust and recorded so in `stage2/prep/l5fp-front1/ported.tsv`.

#[path = "forge_l5fp_front1/cases.rs"]
mod cases;
#[path = "forge_l5fp_front1/common.rs"]
mod common;
#[path = "forge_l5fp_front1/format_cases.rs"]
#[allow(dead_code)]
mod format_cases;
#[path = "forge_l5fp_front1/test_parser_format.rs"]
mod test_parser_format;
#[path = "forge_l5fp_front1/test_parser_import_export_contextual_grammar_ast.rs"]
mod test_parser_import_export_contextual_grammar_ast;
#[path = "forge_l5fp_front1/test_parser_join_set.rs"]
mod test_parser_join_set;
#[path = "forge_l5fp_front1/test_parser_relations.rs"]
mod test_parser_relations;
#[path = "forge_l5fp_front1/test_parser_relationship_metadata_parser.rs"]
mod test_parser_relationship_metadata_parser;
#[path = "forge_l5fp_front1/test_parser_scalar_expressions.rs"]
mod test_parser_scalar_expressions;
#[path = "forge_l5fp_front1/test_parser_window_spec_identity.rs"]
mod test_parser_window_spec_identity;
