//! Forged-input ports of lane l5fp-front1 (L5-FORGE-INDEX §4) whose refusal sits in
//! pietto-semantic's facts (`__post_init__`): one submodule per Python test file, each test's
//! first doc line naming its Python test. The facts come from the test's own source text
//! (parse -> `analyze`), then are rebuilt as `dataclasses.replace` does.

#[path = "forge_l5fp_front1/test_parser_import_export_contextual_grammar_ast.rs"]
mod test_parser_import_export_contextual_grammar_ast;
#[path = "forge_l5fp_front1/test_semantic_decimal_precision_facts.rs"]
mod test_semantic_decimal_precision_facts;
#[path = "forge_l5fp_front1/test_semantic_inline_functions.rs"]
mod test_semantic_inline_functions;
#[path = "forge_l5fp_front1/test_semantic_window_aggregate.rs"]
mod test_semantic_window_aggregate;
#[path = "forge_l5fp_front1/test_sql_qualify.rs"]
mod test_sql_qualify;
#[path = "forge_l5fp_front1/test_sql_window_value_navigation.rs"]
mod test_sql_window_value_navigation;
