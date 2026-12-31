//! Detached editor facts projected from one semantic analysis: a single file whose check
//! succeeds, or each module that a project editor check keeps. Nodes are arena ids of the one
//! [`Ast`] the analysis read. The words of a module and what each names are [`EditorNames`]'.

use std::collections::BTreeSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Id, ImportStatement, ModuleDeclarationKind, Node, NodeId, NodeKind, Script, Span,
};
use pietto_diag::errors::SourceLocation;
use pietto_metadata::_metadata::lineage::{
    FileFacts, Leaf, LineageBuilder, Place, Relation, Target, file_relations, member_fields,
};
use pietto_metadata::_metadata::lineage_document::field_reads;
use pietto_metadata::_metadata::lineage_premises::PremiseFacts;
pub use pietto_project_core::_project::file_relations::lower_file_relations;
use pietto_semantic::semantic::analyzer::query_rows;
use pietto_semantic::semantic::data_rules::checks;
use pietto_semantic::semantic::expressions::TypeExpansions;
use pietto_semantic::semantic::model::{
    RowField, RowSchema, SemanticResult, TypeKind, ValueType, ValueTypeKind,
};
use pietto_semantic::semantic::source_connectors::connector_target;
use pietto_semantic::semantic::total_order::{FileFacts as RowsOf, FileRows};
use pietto_semantic::semantic::typed_places::TypedPlaces;
use pietto_syntax::change::Change;

use crate::_editor_models::{MeasurePlans, measure_plans};
use crate::_editor_names::{
    Checked, EditorColumn, EditorNames, EditorScope, Module, Rows, canonical_text, declared_names,
    list_text,
};

/// Authored roles that an editor needs to distinguish even when the outline uses
/// the same symbol kind. No client should have to parse the wording of a hover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EditorRole {
    Other,
    Let,
    Field,
    Output,
    Table,
    Constant,
    Path,
    Dimension,
    Measure,
}

/// py: `_editor_facts.py:27`: one declaration location and display value detached from
/// semantic state.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorDeclaration {
    pub location: Arc<SourceLocation>,
    pub name: String,
    pub kind: i64,
    pub detail: String,
    /// Native only: a source's database family and the string its connector is called with.
    pub connector: Option<(&'static str, String)>,
    pub role: EditorRole,
}

/// py: `_editor_facts.py:37`: one exact authored use, never a name-based approximation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorUse {
    pub location: Arc<SourceLocation>,
    /// What the name is; uses share one text, which can hold a whole definition.
    pub detail: Arc<str>,
    /// What follows it: how a query computes the measure, the fields that an output reads, the
    /// premises of a relation.
    pub lines: Vec<Arc<str>>,
    pub target: Option<Arc<EditorDeclaration>>,
    /// Type of a binding or output, and any proven overlap at this particular read.
    pub hint: Option<EditorHint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorHint {
    pub value_type: Option<Arc<str>>,
    pub overlaps: bool,
}

impl EditorUse {
    /// All that a hover shows.
    #[must_use]
    pub fn text(&self) -> String {
        let lines = std::iter::once(&self.detail).chain(&self.lines);
        lines.map(|line| &**line).collect::<Vec<_>>().join("\n")
    }
}

/// py: `_editor_facts.py:46`: one import path occurrence and the path of the one module that
/// the module graph resolved it to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorLink {
    pub location: Arc<SourceLocation>,
    pub target: pyvalue::PyStr,
    /// The path as the import writes it.
    pub written: String,
}

/// A place of a document that names source fields: a field of a shape, which names it in each
/// source of the shape, or an authored read of a source's field.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorField {
    pub location: Arc<SourceLocation>,
    pub fields: Vec<Arc<Leaf>>,
    pub declaration: bool,
}

/// One place of a document where a table's or query's value or row role reads a source field, as
/// `explain --lineage --uses` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorReader {
    pub location: Arc<SourceLocation>,
    pub field: Arc<Leaf>,
}

/// py: `_editor_facts.py:55`: the pure editor projection for one source document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EditorFacts {
    pub declarations: Vec<Arc<EditorDeclaration>>,
    pub uses: Vec<Arc<EditorUse>>,
    pub links: Vec<Arc<EditorLink>>,
    /// In source order, as `readers`.
    pub fields: Vec<EditorField>,
    pub readers: Vec<EditorReader>,
    /// What completion offers beside the vocabulary.
    pub scope: Arc<EditorScope>,
}

impl EditorFacts {
    /// Add the column lineage of the tables and queries of the document at `path`, `relations`,
    /// and its shape fields, `declared`, with the source fields each declares.
    pub fn add_lineage(
        &mut self,
        relations: &[Arc<Relation>],
        declared: IndexMap<Arc<SourceLocation>, Vec<Arc<Leaf>>>,
    ) {
        let mut readers = BTreeSet::new();
        for relation in relations {
            for read in &relation.reads {
                if let Target::Source(field) = &read.target {
                    self.fields.push(EditorField {
                        location: Arc::clone(&read.location),
                        fields: vec![Arc::clone(field)],
                        declaration: false,
                    });
                }
            }
            readers.extend(
                field_reads(relation).map(|(_, _, field, location)| EditorReader {
                    location: Arc::clone(location),
                    field: Arc::clone(field),
                }),
            );
        }
        self.readers = readers.into_iter().collect();
        let declared = declared.into_iter().map(|(location, fields)| EditorField {
            location,
            fields,
            declaration: true,
        });
        self.fields.extend(declared);
        self.fields.sort();
    }
}

/// The facts of one single file that checks: its text, its script as the author wrote it, its change
/// blocks, and what the check found, `semantic` and `types`.
pub fn single_file_editor_facts(
    ast: &Ast,
    (script, changes, text): (Id<Script>, &[Change], &str),
    (semantic, types): (&SemanticResult, &TypedPlaces),
    path: Option<&pyvalue::PyStr>,
) -> Arc<EditorFacts> {
    let model = &*semantic.model;
    let place = Place::default();
    let found = FileFacts {
        ast,
        script,
        members: member_fields(&model.model_reads),
    };
    let premises = PremiseFacts::of_file(ast, script, model).ok();
    let mut builder = LineageBuilder::new(ast, &found).worded();
    if let Some(premises) = &premises {
        builder = builder.premised(premises);
    }
    let relations: Vec<_> = file_relations(ast, script)
        .into_iter()
        .filter_map(|node| builder.relation(node, &place).ok())
        .collect();
    for check in checks(ast, script) {
        // A read that the walk cannot place leaves the block's other words.
        let _ = builder.check(check, &place);
    }
    for model in ast.get(script).models.clone() {
        builder.model(model, &place);
    }
    let (words, built) = builder.into_words();
    let mut rows = Rows::new();
    for (relation, schema) in &model.relation_row_schemas {
        let span = span(ast, relation.raw());
        if span.occurrence == 0 && !schema.is_unknown {
            rows.insert(
                (None, (span.line, span.column)),
                columns(ast, schema, &model.type_expansions),
            );
        }
    }
    let module = Module {
        place: place.clone(),
        text,
        script,
        changes,
        names: declared_names(ast, script, &place),
    };
    let modules = [module];
    let measures = measures(ast, semantic);
    let names = EditorNames::new(
        Checked {
            ast,
            facts: &found,
            types,
            rows: &rows,
            relations: &built,
            models: &semantic.models,
            aliases: Some(&model.type_expansions),
            measures: &measures,
            path,
        },
        &modules,
    );
    let [module] = &modules;
    let (uses, scope) = names.module(module, &words, &relations);
    let mut facts = EditorFacts {
        declarations: declarations(ast, script, changes, path),
        uses,
        scope: Arc::new(scope),
        ..EditorFacts::default()
    };
    let mut declared: IndexMap<_, Vec<_>> = IndexMap::new();
    for (source, schema) in &model.source_row_schemas {
        for (field, row) in &schema.fields {
            if let Some(definition) = row.definition {
                let leaf = Leaf {
                    place: place.clone(),
                    source: ast.get(*source).name.clone(),
                    field: field.clone(),
                };
                let location = _location(ast, definition.raw(), path);
                declared.entry(location).or_default().push(Arc::new(leaf));
            }
        }
    }
    facts.add_lineage(&relations, declared);
    Arc::new(facts)
}

/// How each query of a file computes the measures that it reads.
fn measures(ast: &Ast, semantic: &SemanticResult) -> MeasurePlans {
    let model = &*semantic.model;
    let mut queries = model.model_reads.queries.iter();
    let mut found = MeasurePlans::new();
    if queries.any(|query| !query.measures.is_empty()) {
        let mut rows = FileRows::new(ast, RowsOf::from(model), &semantic.diagnostics);
        let mut rows = |query: &_| query_rows(ast, model, &mut rows, query);
        measure_plans(ast, &model.model_reads, None, &mut rows, &mut found);
    }
    found
}

fn columns(ast: &Ast, schema: &RowSchema, aliases: &TypeExpansions) -> Vec<EditorColumn> {
    let column = |field: &RowField, elements: Vec<EditorColumn>| EditorColumn {
        name: field.name.clone(),
        type_text: match &field.elements {
            Some(_) => list_text(&elements),
            None if field.resolved_type.kind == TypeKind::Unknown => String::new(),
            None => canonical_text(
                ast,
                &ValueType {
                    resolved_type: Arc::clone(&field.resolved_type),
                    nullability: field.nullability,
                    kind: ValueTypeKind::Known,
                    digits: field.digits,
                },
                Some(aliases),
            ),
        },
        nullability: field.nullability,
        stands_for: None,
        elements,
    };
    let elements = |field: &RowField| {
        (field.elements.as_ref()).map_or_else(Vec::new, |elements| columns(ast, elements, aliases))
    };
    (schema.fields.values())
        .map(|field| column(field, elements(field)))
        .collect()
}

/// The outline of one module: its declarations and its check and change blocks, in source order.
/// No statement SQL, database objects or literal values survive.
pub fn declarations(
    ast: &Ast,
    script: Id<Script>,
    changes: &[Change],
    path: Option<&pyvalue::PyStr>,
) -> Vec<Arc<EditorDeclaration>> {
    let mut found: Vec<_> = (authored_declarations(ast, script).into_iter())
        .filter_map(|definition| _declaration(ast, definition, path))
        .collect();
    found.extend(changes.iter().map(|change| {
        Arc::new(EditorDeclaration {
            name: change.name().to_owned(),
            kind: 5,
            detail: format!("change {}", change.name()),
            role: EditorRole::Other,
            connector: None,
            location: _span_location(change.span(), path),
        })
    }));
    found.sort_by_key(|declaration| (declaration.location.line, declaration.location.column));
    found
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
        .chain(script.models.iter().map(|model| model.raw()))
        .collect();
    declarations.sort_by_key(|&item| {
        let span = span(ast, item);
        (span.line, span.column)
    });
    declarations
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
        written: ast.get(statement).target.clone(),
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
        role: match ast.node(definition) {
            Node::TableDef(_) => EditorRole::Table,
            Node::BlockRelationDef(node) if node.kind == ModuleDeclarationKind::Table => {
                EditorRole::Table
            }
            Node::SetRelationDef(node) if node.kind == ModuleDeclarationKind::Table => {
                EditorRole::Table
            }
            Node::ValuesRelationDef(node) if node.kind == ModuleDeclarationKind::Table => {
                EditorRole::Table
            }
            Node::ConstantDef(_) => EditorRole::Constant,
            _ => EditorRole::Other,
        },
        connector: match ast.node(definition) {
            Node::SourceDef(source) => match connector_target(ast, source.connector) {
                (Some(family), Some(text)) => Some((family, text)),
                _ => None,
            },
            _ => None,
        },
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
        Node::ValuesRelationDef(node) => return node.kind.value().to_owned(),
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
