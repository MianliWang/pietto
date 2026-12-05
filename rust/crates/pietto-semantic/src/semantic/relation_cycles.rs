//! Mirror of `pietto.semantic.relation_cycles` (`src/pietto/semantic/relation_cycles.py`, 124 lines; Pietto 191f0eed).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    AnyExpr, Ast, Definition, FromClause, Id, JoinClause, QueryDef, Script, SourceDef, TableDef,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};

use crate::py::FromClauseOrJoinClauseOrAnyExpr as Edge;

/// py: `semantic/relation_cycles.py:18`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelationDefinition {
    SourceDef(Id<SourceDef>),
    TableDef(Id<TableDef>),
    QueryDef(Id<QueryDef>),
}

/// py: `semantic/relation_cycles.py:19`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DerivedRelation {
    TableDef(Id<TableDef>),
    QueryDef(Id<QueryDef>),
}

impl DerivedRelation {
    fn input_clause(self, ast: &Ast) -> Id<FromClause> {
        match self {
            Self::TableDef(id) => ast.get(id).from_clause,
            Self::QueryDef(id) => ast.get(id).from_clause,
        }
    }

    fn join_clauses(self, ast: &Ast) -> &[Id<JoinClause>] {
        match self {
            Self::TableDef(id) => &ast.get(id).join_clauses,
            Self::QueryDef(id) => &ast.get(id).join_clauses,
        }
    }

    fn name(self, ast: &Ast) -> &str {
        match self {
            Self::TableDef(id) => &ast.get(id).name,
            Self::QueryDef(id) => &ast.get(id).name,
        }
    }
}

/// `isinstance(target, (TableDef, QueryDef))`.
fn derived(target: Option<RelationDefinition>) -> Option<DerivedRelation> {
    match target? {
        RelationDefinition::TableDef(id) => Some(DerivedRelation::TableDef(id)),
        RelationDefinition::QueryDef(id) => Some(DerivedRelation::QueryDef(id)),
        RelationDefinition::SourceDef(_) => None,
    }
}

/// py: `semantic/relation_cycles.py:22` — find table/query dependency cycles
/// in deterministic source order.
///
/// A relation reads its FROM input and, with `join_resolutions` (single
/// files), each JOIN target in JOIN order. The walk follows those reads depth
/// first from each relation in source order, and each FROM or JOIN clause
/// that closes a cycle on its path reports that cycle. Every relation on a
/// cycle is returned, also one that no reported cycle names.
pub fn check_relation_cycles(
    ast: &Ast,
    script: Id<Script>,
    from_resolutions: &IndexMap<Id<FromClause>, RelationDefinition>,
    join_resolutions: Option<&IndexMap<Id<JoinClause>, RelationDefinition>>,
    any_dependencies: &[(DerivedRelation, Id<AnyExpr>, Option<RelationDefinition>)],
) -> (BTreeSet<DerivedRelation>, Vec<Arc<Diagnostic>>) {
    let definitions = &ast.get(script).definitions;
    let mut walk = Walk {
        ast,
        from_resolutions,
        join_resolutions,
        any_dependencies,
        // Tarjan's strongly connected components over the same walk: a
        // relation's discovery index becomes `closed`, above every index,
        // once its component is complete.
        closed: definitions.len(),
        discovery: HashMap::new(),
        stack: Vec::new(),
        stack_indexes: HashMap::new(),
        component_stack: Vec::new(),
        cyclic_relations: BTreeSet::new(),
        diagnostics: Vec::new(),
    };
    for definition in definitions {
        let definition = match *definition {
            Definition::TableDef(id) => DerivedRelation::TableDef(id),
            Definition::QueryDef(id) => DerivedRelation::QueryDef(id),
            _ => continue,
        };
        if !walk.discovery.contains_key(&definition) {
            walk.visit(definition);
        }
    }
    (walk.cyclic_relations, walk.diagnostics)
}

struct Walk<'a> {
    ast: &'a Ast,
    from_resolutions: &'a IndexMap<Id<FromClause>, RelationDefinition>,
    join_resolutions: Option<&'a IndexMap<Id<JoinClause>, RelationDefinition>>,
    any_dependencies: &'a [(DerivedRelation, Id<AnyExpr>, Option<RelationDefinition>)],
    closed: usize,
    discovery: HashMap<DerivedRelation, usize>,
    stack: Vec<DerivedRelation>,
    stack_indexes: HashMap<DerivedRelation, usize>,
    component_stack: Vec<DerivedRelation>,
    cyclic_relations: BTreeSet<DerivedRelation>,
    diagnostics: Vec<Arc<Diagnostic>>,
}

impl Walk<'_> {
    /// The lowest discovery index `definition` reaches in an open component;
    /// it is its own exactly when its component is complete.
    fn visit(&mut self, definition: DerivedRelation) -> usize {
        let ast = self.ast;
        let mut low = self.discovery.len();
        self.discovery.insert(definition, low);
        self.stack_indexes.insert(definition, self.stack.len());
        self.stack.push(definition);
        let component_start = self.component_stack.len();
        self.component_stack.push(definition);

        let from_clause = definition.input_clause(ast);
        let mut edges: Vec<(Edge, Option<RelationDefinition>)> = vec![(
            Edge::FromClause(from_clause),
            self.from_resolutions.get(&from_clause).copied(),
        )];
        if let Some(join_resolutions) = self.join_resolutions {
            edges.extend(definition.join_clauses(ast).iter().map(|clause| {
                (
                    Edge::JoinClause(*clause),
                    join_resolutions.get(clause).copied(),
                )
            }));
        }
        edges.extend(
            self.any_dependencies
                .iter()
                .filter(|(owner, _, _)| *owner == definition)
                .map(|(_, expression, target)| (Edge::AnyExpr(*expression), *target)),
        );
        for (edge, target) in edges {
            let Some(target) = derived(target) else {
                continue;
            };
            let Some(&found) = self.discovery.get(&target) else {
                low = low.min(self.visit(target));
                continue;
            };
            if let Some(&start) = self.stack_indexes.get(&target) {
                let cycle = self.stack[start..].to_vec();
                self.cyclic_relations.extend(cycle.iter().copied());
                self.diagnostics.push(_cycle_diagnostic(ast, &edge, &cycle));
            }
            low = low.min(found);
        }

        self.stack.pop();
        self.stack_indexes.remove(&definition);
        if low == self.discovery[&definition] {
            let component = self.component_stack.split_off(component_start);
            for member in &component {
                self.discovery.insert(*member, self.closed);
            }
            if component.len() > 1 {
                self.cyclic_relations.extend(component);
            }
        }
        low
    }
}

/// py: `semantic/relation_cycles.py:104` — report one cycle at the dependency
/// edge that closes it.
pub fn _cycle_diagnostic(
    ast: &Ast,
    closing_edge: &Edge,
    cycle: &[DerivedRelation],
) -> Arc<Diagnostic> {
    let span = match *closing_edge {
        Edge::FromClause(id) => &ast.get(id).span,
        Edge::JoinClause(id) => &ast.get(id).span,
        Edge::AnyExpr(id) => &ast.get(id).span,
    };
    let mut names: Vec<&str> = cycle
        .iter()
        .map(|definition| definition.name(ast))
        .collect();
    names.push(names[0]);
    Arc::new(Diagnostic::new(
        "PIE-S2302",
        Severity::Error,
        format!("Relation cycle detected: {}", names.join(" -> ")),
        Arc::new(SourceLocation::new(
            span.path.as_deref().map(str::to_owned),
            span.line.into(),
            span.column.into(),
            Some(span.end_line.into()),
            Some(span.end_column.into()),
        )),
        None,
    ))
}
