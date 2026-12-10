//! `tests/test_parser_join_set.py` (base `c32efdd`).

use std::sync::Arc;

use pietto_project_core::_project::model::ProjectRelationRowSchemaReason;
use pietto_project_core::_project::module_catalog::occ_def_name;

use crate::forge::Project;

const BASE: &str = "shape Row:\n    id: Int\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = \
                    postgres.table(\"rhs\")\nrelationship link(l: Row, r: Row):\n    l.id == r.id\n";

/// tests/test_parser_join_set.py::test_set_semantic_carrier_rejects_stolen_concrete_source_state
#[test]
fn test_set_semantic_carrier_rejects_stolen_concrete_source_state() {
    let source =
        format!("{BASE}query combined:\n    union all:\n        from lhs\n        from rhs\n");
    let (stages, result) = Project::new("set_carrier", &[("main.pietto", &source)]).completed();
    let ast = &stages.ast;
    let facts: Vec<_> = result
        .completion
        .plan
        .fragments
        .iter()
        .map(|fragment| fragment.semantic_facts())
        .collect();
    let named = |name: &str| {
        facts
            .iter()
            .find(|fact| occ_def_name(ast, &fact.owner.definition) == Some(name))
            .cloned()
            .expect(name)
    };
    let (source_fact, set_fact) = (named("lhs"), named("combined"));
    assert_eq!(
        set_fact.state.reason,
        ProjectRelationRowSchemaReason::RelationalSyntaxUnsupported
    );
    set_fact.__post_init__(ast).expect("the completed facts");
    let mut base_row_fact = (*set_fact.base_row_fact).clone();
    base_row_fact.state = Arc::clone(&source_fact.state);
    assert_py_err!(
        replace!(&*set_fact => ast; state = Arc::clone(&source_fact.state), base_row_fact = Arc::new(base_row_fact)),
        ValueError,
        "Set syntax"
    );
}
