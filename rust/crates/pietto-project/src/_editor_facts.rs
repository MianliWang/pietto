//! Mirror of `pietto._editor_facts` (`src/pietto/_editor_facts.py`, 249 lines; Pietto 191f0eed).
//!
//! Detached editor facts projected from one semantic analysis: a single file whose check
//! succeeds, or each module that a project editor check keeps. Nodes are arena ids of the one
//! [`Ast`] the analysis read; `type(node).__name__` is [`NodeKind::name`].

use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, Definition, Id, ImportStatement, Node, NodeId, NodeKind, Script, Span,
};
use pietto_diag::errors::SourceLocation;
pub use pietto_project_core::_project::file_relations::lower_file_relations;
use pietto_semantic::py::SourceDefOrTableDefOrQueryDef;
use pietto_semantic::semantic::model::SemanticModel;

/// py: `_editor_facts.py:27`: one declaration location and display value detached from
/// semantic state.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorDeclaration {
    pub location: Arc<SourceLocation>,
    pub name: String,
    pub kind: i64,
    pub detail: String,
}

/// py: `_editor_facts.py:37`: one exact authored use, never a name-based approximation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorUse {
    pub location: Arc<SourceLocation>,
    pub detail: String,
    pub target: Option<Arc<EditorDeclaration>>,
}

/// py: `_editor_facts.py:46`: one import path occurrence and the path of the one module that
/// the module graph resolved it to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorLink {
    pub location: Arc<SourceLocation>,
    pub target: pyvalue::PyStr,
}

/// py: `_editor_facts.py:55`: the pure editor projection for one source document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorFacts {
    pub declarations: Vec<Arc<EditorDeclaration>>,
    pub uses: Vec<Arc<EditorUse>>,
    pub links: Vec<Arc<EditorLink>>,
}

impl EditorFacts {
    /// Detach changes while their source and verified shape references are in
    /// hand. No statement SQL, database objects or literal values survive.
    pub fn changes(
        changes: &[pietto_syntax::change::Change],
        path: Option<&pyvalue::PyStr>,
    ) -> Self {
        let mut facts = Self::default();
        for change in changes {
            facts.declarations.push(Arc::new(EditorDeclaration {
                name: change.name().to_owned(),
                kind: 5,
                detail: format!("change {}", change.name()),
                location: _span_location(change.span(), path),
            }));
            for reference in change
                .statements()
                .iter()
                .filter_map(|step| step.shape.as_ref())
            {
                let detail = format!("shape {}", reference.name.text);
                facts.uses.push(Arc::new(EditorUse {
                    location: _span_location(&reference.name.span, path),
                    detail: detail.clone(),
                    target: Some(Arc::new(EditorDeclaration {
                        location: _span_location(&reference.declaration, path),
                        name: reference.name.text.clone(),
                        kind: 5,
                        detail,
                    })),
                }));
            }
        }
        facts
    }

    /// The check blocks of `script`, each a declaration `check NAME`: the project reads them apart
    /// from the script its other facts come from.
    pub fn checks(ast: &Ast, script: Id<Script>, path: Option<&pyvalue::PyStr>) -> Self {
        Self {
            declarations: pietto_semantic::semantic::data_rules::checks(ast, script)
                .into_iter()
                .filter_map(|check| _declaration(ast, check.raw(), path))
                .collect(),
            ..Self::default()
        }
    }

    /// Merge only into a module that the editor check already retained.
    pub fn add_changes(facts: &mut Arc<Self>, changes: Self) {
        if changes.declarations.is_empty() {
            return;
        }
        let current = Arc::make_mut(facts);
        if !changes.uses.is_empty() {
            // Match the complete verified declaration, including its path and
            // source range. A same-named shape elsewhere is never a substitute.
            let kept: std::collections::HashSet<_> = current.declarations.iter().collect();
            current.uses.extend(changes.uses.into_iter().filter(|item| {
                item.target
                    .as_ref()
                    .is_some_and(|target| kept.contains(target))
            }));
        }
        current.declarations.extend(changes.declarations);
        current
            .declarations
            .sort_by_key(|d| (d.location.line, d.location.column));
    }
}

fn relation_node(relation: &SourceDefOrTableDefOrQueryDef) -> NodeId {
    match relation {
        SourceDefOrTableDefOrQueryDef::SourceDef(id) => id.raw(),
        SourceDefOrTableDefOrQueryDef::TableDef(id) => id.raw(),
        SourceDefOrTableDefOrQueryDef::QueryDef(id) => id.raw(),
    }
}

/// py: `_editor_facts.py:63`: project exact single-file type and FROM resolutions, JOIN field
/// reads and relationship calls into pure values.
pub fn single_file_editor_facts(
    ast: &Ast,
    script: Id<Script>,
    model: &SemanticModel,
    path: Option<&pyvalue::PyStr>,
) -> Arc<EditorFacts> {
    let declarations = authored_declarations(ast, script)
        .into_iter()
        .filter_map(|definition| _declaration(ast, definition, path))
        .collect();
    let mut uses = Vec::new();
    for (from_clause, target) in &model.from_resolutions {
        let target = relation_node(target);
        // Local names are scoped to a block. Their lowered bindings and
        // the type carriers of VALUES have no public top-level definition.
        if ast
            .node(target)
            .text_field("name")
            .is_some_and(|name| name.starts_with('$'))
        {
            continue;
        }
        uses.push(Arc::new(EditorUse {
            location: _location(ast, from_clause.raw(), path),
            detail: _display(ast, target),
            target: _declaration(ast, target, path),
        }));
    }
    // Only the occurrence the author wrote: a copy that inlining a def, expanding a
    // relationship call or rewriting max or min adds has occurrence above 0.
    for (type_expr, resolved) in &model.type_resolutions {
        if ast.get(*type_expr).span.occurrence != 0 {
            continue;
        }
        // The hover shows the canonical type, as in a project; the target stays the direct
        // declaration, such as an alias. Analysis expands every resolved type expression.
        let canonical = &model.type_expansions[type_expr];
        let target = resolved
            .definition
            .filter(|&definition| Definition::of(ast, definition).is_some())
            .and_then(|definition| _declaration(ast, definition, path));
        uses.push(Arc::new(EditorUse {
            location: _location(ast, type_expr.raw(), path),
            detail: format!("{} {}", canonical.kind.value(), canonical.name),
            target,
        }));
    }
    for joins in model.relation_joins.values() {
        for (read_expression, read) in &joins.field_reads {
            if span(ast, read_expression.raw()).occurrence != 0 {
                continue;
            }
            // Python's `{item.ordinal: item.relation}[read.input]`: the last input wins.
            let relation = joins
                .inputs
                .iter()
                .rev()
                .find(|item| item.ordinal == read.input)
                .map(|item| &item.relation)
                .expect("a JOIN field read names one of its inputs");
            let schema = match relation {
                SourceDefOrTableDefOrQueryDef::SourceDef(source) => {
                    model.source_row_schemas.get(source)
                }
                _ => None,
            };
            let definition = schema
                .and_then(|schema| schema.fields.get(&read.field))
                .and_then(|row| row.definition);
            uses.push(editor_use(
                ast,
                read_expression.raw(),
                &format!("field {}", read.field),
                definition
                    .map(|definition| editor_binding(ast, definition.raw(), "field", path))
                    .as_ref(),
                path,
            ));
        }
    }
    for call in &model.relationship_calls {
        let callee = ast.get(call.call).callee.raw();
        if span(ast, callee).occurrence != 0 {
            continue;
        }
        let declaration = call.template.declaration;
        uses.push(editor_use(
            ast,
            callee,
            &format!("relationship {}", ast.get(declaration).name),
            _declaration(ast, declaration.raw(), path).as_ref(),
            path,
        ));
    }
    Arc::new(EditorFacts {
        declarations,
        uses,
        links: Vec::new(),
    })
}

/// py: `_editor_facts.py:145`: every currently admitted named top-level declaration in source
/// order (a stable sort by line and column).
pub fn authored_declarations(ast: &Ast, script: Id<Script>) -> Vec<NodeId> {
    let script = ast.get(script);
    let mut declarations: Vec<NodeId> = script
        .definitions
        .iter()
        .map(|definition| definition.raw())
        .chain(
            script
                .relationship_templates
                .iter()
                .map(|template| template.raw()),
        )
        .chain(script.constants.iter().map(|constant| constant.raw()))
        .collect();
    declarations.sort_by_key(|&item| {
        let span = span(ast, item);
        (span.line, span.column)
    });
    declarations
}

/// py: `_editor_facts.py:158`: detach a named declaration, or refuse a node without that
/// identity.
pub fn editor_declaration(
    ast: &Ast,
    definition: NodeId,
    path: Option<&pyvalue::PyStr>,
) -> Option<Arc<EditorDeclaration>> {
    _declaration(ast, definition, path)
}

/// py: `_editor_facts.py:166`: build one detached use after its caller already proved its
/// binding.
pub fn editor_use(
    ast: &Ast,
    node: NodeId,
    detail: &str,
    target: Option<&Arc<EditorDeclaration>>,
    path: Option<&pyvalue::PyStr>,
) -> Arc<EditorUse> {
    Arc::new(EditorUse {
        location: _location(ast, node, path),
        detail: detail.to_owned(),
        target: target.cloned(),
    })
}

/// py: `_editor_facts.py:178`: detach a field, `let` or relation-let target (a `FieldDef`,
/// `LetBinding` or `LetRelationDef`), which is no top-level declaration, after its caller proved
/// the binding.
pub fn editor_binding(
    ast: &Ast,
    node: NodeId,
    word: &str,
    path: Option<&pyvalue::PyStr>,
) -> Arc<EditorDeclaration> {
    let name = ast
        .node(node)
        .text_field("name")
        .expect("a field, let or relation-let binding has a name");
    Arc::new(EditorDeclaration {
        location: _location(ast, node, path),
        name: name.to_owned(),
        kind: if word == "field" { 8 } else { 13 },
        detail: format!("{word} {name}"),
    })
}

/// py: `_editor_facts.py:192`: detach one import path after its caller resolved it to one
/// module.
pub fn editor_link(
    ast: &Ast,
    statement: Id<ImportStatement>,
    target: &pyvalue::PyStr,
    path: &pyvalue::PyStr,
) -> Arc<EditorLink> {
    Arc::new(EditorLink {
        location: _span_location(&ast.get(statement).target_span, Some(path)),
        target: target.clone(),
    })
}

/// py: `_editor_facts.py:200`
pub fn _declaration(
    ast: &Ast,
    definition: NodeId,
    path: Option<&pyvalue::PyStr>,
) -> Option<Arc<EditorDeclaration>> {
    let name = ast
        .node(definition)
        .text_field("name")
        .filter(|name| !name.is_empty())?;
    let kind = match ast.kind(definition) {
        NodeKind::EnumDef => 10,
        NodeKind::FunctionDef | NodeKind::RelationshipTemplate => 12,
        NodeKind::SourceDef => 13,
        NodeKind::ConstantDef => 14,
        _ => 5,
    };
    Some(Arc::new(EditorDeclaration {
        location: _location(ast, definition, path),
        name: name.to_owned(),
        kind,
        detail: format!("{} {name}", _kind(ast, definition)),
    }))
}

/// py: `_editor_facts.py:221`
pub fn _display(ast: &Ast, definition: NodeId) -> String {
    let name = ast
        .node(definition)
        .text_field("name")
        .expect("a definition has a name");
    format!("{} {name}", _kind(ast, definition))
}

/// py: `_editor_facts.py:225`: the authored declaration keyword, or `constant`, which has none.
pub fn _kind(ast: &Ast, definition: NodeId) -> String {
    match ast.node(definition) {
        Node::SetRelationDef(node) => return node.kind.value().to_owned(),
        Node::BlockRelationDef(node) => return node.kind.value().to_owned(),
        _ => {}
    }
    match ast.kind(definition) {
        NodeKind::ConstantDef => "constant".to_owned(),
        NodeKind::FunctionDef => "def".to_owned(),
        NodeKind::RelationshipTemplate => "relationship".to_owned(),
        NodeKind::CheckRuleDef => "check".to_owned(),
        kind => {
            let name = kind.name();
            name.strip_suffix("Def").unwrap_or(name).to_lowercase()
        }
    }
}

fn span(ast: &Ast, node: NodeId) -> &Span {
    ast.node(node)
        .span()
        .expect("an editor node is a Node with a span")
}

/// py: `_editor_facts.py:238`
pub fn _location(ast: &Ast, node: NodeId, path: Option<&pyvalue::PyStr>) -> Arc<SourceLocation> {
    _span_location(span(ast, node), path)
}

/// py: `_editor_facts.py:242`
pub fn _span_location(span: &Span, path: Option<&pyvalue::PyStr>) -> Arc<SourceLocation> {
    Arc::new(SourceLocation::new(
        span.path.as_deref().or(path).cloned(),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    ))
}
