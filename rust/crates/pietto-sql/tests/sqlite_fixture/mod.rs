//! Build the grouped relation and its reader for the SQLite stage tests.

use std::sync::Arc;

use pietto_ir::ir::builder::build_ir;
use pietto_ir::ir::model::{DefinitionIR, RelationIR};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_syntax::parser_api::parse_source;

/// The groups `parts` as `window_stages` names them, and the relation `reader` over them.
pub(crate) fn statement(reader: &str) -> Vec<Arc<RelationIR>> {
    let source = format!(
        "\
shape A:
    id: Int
    k: Int
    n: Int

source a: A = sqlite.table(\"a\")

table parts:
    from a
    group by k
    select:
        k
        total = count()
        share = 100 / max(n)

table others:
    from a
    group by k
    select:
        k
        total = count()

query q:
    from parts
{reader}
    select:
        parts.share
"
    );
    let parsed = parse_source(&source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let checked = analyze(&mut ast, parsed.ast.expect("a script"), None);
    let script = checked.script.expect("an analysed script");
    let built = build_ir(&ast, script, &checked.model).expect("the IR");
    assert!(built.diagnostics.is_empty(), "{:?}", built.diagnostics);
    let ir = built.ir.clone().expect("the IR");
    let relations = ir.definitions.iter().filter_map(|item| match item {
        DefinitionIR::RelationIR(relation) => Some(relation.clone()),
        _ => None,
    });
    let mut relations: Vec<_> = relations.collect();
    Arc::make_mut(&mut relations[0]).name = "$groups$q".to_owned();
    relations
}
