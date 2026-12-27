//! Lane helpers of l5fp-pcore2 (beyond l5fx-pcore's `forge` fixtures).
#![allow(dead_code)] // each submodule uses part of it

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Id, Script};
use pietto_diag::errors::StrOrPath;
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
    ProjectRowFieldProvenance, ProjectRowResultRole, ProjectRowSchema,
};

/// `schema_version = 1` with `include = [...]` and `exclude = []` (the Python `_project_root`).
pub fn schema_v1(include: &[&str]) -> String {
    let include: Vec<String> = include.iter().map(|item| format!("\"{item}\"")).collect();
    format!(
        "schema_version = 1\n\n[sources]\ninclude = [{}]\nexclude = []\n",
        include.join(", ")
    )
}

/// `_row_field(name, provenance=...)`: a non-null builtin `Int` field.
pub fn row_field(
    name: &str,
    provenance: Option<Arc<ProjectRowFieldProvenance>>,
) -> ProjectRowField {
    ProjectRowField {
        name: name.to_owned(),
        resolved_type: Arc::new(ProjectResolvedType {
            name: "Int".to_owned(),
            kind: ProjectResolvedTypeKind::Builtin,
            symbol: None,
            nested: None,
            digits: Default::default(),
        }),
        nullability: ProjectRowFieldNullability::NonNull,
        field_def: None,
        provenance,
        result_role: ProjectRowResultRole::OrdinaryRowValue,
    }
}

/// `_row_schema(*names)`.
pub fn row_schema(names: &[&str]) -> Arc<ProjectRowSchema> {
    Arc::new(ProjectRowSchema {
        fields: (names.iter())
            .map(|name| (name.to_string(), Arc::new(row_field(name, None))))
            .collect(),
        is_unknown: false,
    })
}

/// `ProjectRowSchema(is_unknown=True)`.
pub fn unknown_schema() -> Arc<ProjectRowSchema> {
    Arc::new(ProjectRowSchema {
        fields: Default::default(),
        is_unknown: true,
    })
}

/// `parse_source(source, path=path)` (asserted clean): its arena and root script.
pub fn parse(source: &str, path: &str) -> (Ast, Id<Script>) {
    let path = pyvalue::PyStr::from(path);
    let parsed = pietto_syntax::parser_api::parse_source(source, Some(StrOrPath::Str(&path)));
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    (parsed.nodes, parsed.ast.expect("a script"))
}

/// The script's definitions.
pub fn definitions(ast: &Ast, script: Id<Script>) -> Vec<Definition> {
    ast.get(script).definitions.clone()
}

/// `schema_version = {version}` with `include = ["*.pietto"]` (the Python `_configured_project`).
pub fn configured(version: u32) -> String {
    format!("schema_version = {version}\n\n[sources]\ninclude = [\"*.pietto\"]\n")
}

/// The relation definition `name` of the parsed input `module_path` (`_definition`).
pub fn relation_definition(
    ast: &Ast,
    parsed: &pietto_project_core::_project::model::ProjectParseCheckResult,
    module_path: &str,
    name: &str,
) -> pietto_project_core::_project::module_relation_resolution::_DefinitionT {
    use pietto_project_core::_project::module_relation_resolution::_DefinitionT as D;
    (parsed.parsed_inputs.iter())
        .filter(|input| input.path.as_str() == Some(module_path))
        .flat_map(|input| ast.get(input.script).definitions.iter())
        .find_map(|definition| match *definition {
            Definition::SourceDef(id) if ast.get(id).name == name => Some(D::SourceDef(id)),
            Definition::TableDef(id) if ast.get(id).name == name => Some(D::TableDef(id)),
            Definition::QueryDef(id) if ast.get(id).name == name => Some(D::QueryDef(id)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Relation definition not found: {module_path}:{name}"))
}

/// `_pietto_project_completion_ledger._project_files()` (slice 7): `a.pietto` .. `c.pietto`.
pub fn slice7_files() -> [(&'static str, String); 3] {
    [
        (
            "a.pietto",
            "from \"b.pietto\" import query Public as JoinedInput\nshape LocalRow:\n    id: Int\nsource local_rows: LocalRow = postgres.table(\"local_rows\")\nquery downstream_b:\n    from JoinedInput\n    select:\n        id\nquery downstream_c:\n    from downstream_b\n    select:\n        id\nquery unsupported_join:\n    from JoinedInput\n    let local = local_rows\n    inner join local\n    select:\n        id\n".to_owned(),
        ),
        (
            "b.pietto",
            "from \"c.pietto\" import query joined_a as Public\nexport query Public\n".to_owned(),
        ),
        (
            "c.pietto",
            "shape CustomerRow:\n    id: Int\n    customer_key = unique(id)\nshape OrderRow:\n    id: Int\n    customer_id: Int\n    amount: Int | None\n    order_key = unique(id)\nsource customers: CustomerRow = postgres.table(\"customers\")\nsource orders: OrderRow = postgres.table(\"orders\")\nsource opaque = postgres.table(\"opaque\")\nquery plain:\n    from orders\n    select:\n        id\nrelationship customer_orders(customer: CustomerRow, orders: OrderRow):\n    customer.id == orders.customer_id\nquery joined_a:\n    from customers\n    let order_input = orders\n    inner join order_input on customer_orders(customers, order_input)\n    select:\n        id\nquery repeated_join:\n    from customers\n    let first_orders = orders\n    inner join first_orders on customer_orders(customers, first_orders)\n    let second_orders = orders\n    inner join second_orders on customer_orders(customers, second_orders)\n    select:\n        id\nquery computed_orders:\n    from orders\n    select:\n        customer_id\n        adjusted = amount + 1\nquery lineage_blocked_join:\n    from customers\n    let computed = computed_orders\n    inner join computed on customers.id == computed.customer_id\n    select:\n        id\nquery unknown_child:\n    from opaque\n    select:\n        id\nexport query joined_a\n".to_owned(),
        ),
    ]
}
