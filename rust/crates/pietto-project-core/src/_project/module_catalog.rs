//! Mirror of `pietto._project.module_catalog` (`src/pietto/_project/module_catalog.py`, 949 lines; Pietto 191f0eed).
//!
//! `object`-typed AST parameters (`authored`) are a raw [`NodeId`]; `type(x) is C` reads
//! `ast.kind`. Building a relation view pushes nodes, so the builders take `&mut Ast`.
#![allow(clippy::type_complexity)] // Python signatures kept (RS-6)
#![allow(clippy::wrong_self_convention)] // Python names kept (RS-6)

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, Definition, FieldValue, FromClause, Id, JoinClause, ModuleDeclarationKind, NodeId,
    NodeKind, QueryDef, QueryLetDeclaration, QueryParameter, RelationBody, SelectFrom,
    SetRelationDef, Span, TableDef, TableFunctionFromClause, TableFunctionRelationDef,
    UnnestRelationDef, ValuesRelationDef,
};
use pietto_ast::syntax_admission::{Body, unnest_lets};
use pyvalue::{PyError, PyErrorKind};

use crate::_project::model::{
    _classify_project_definition, ProjectNominalDeclarationIdentity, ProjectParsedInput,
    ProjectSymbolKind, ProjectSymbolNamespace,
};
use crate::_project::module_carrier::{
    ProjectCompilationMode, ProjectLogicalModule, ProjectModuleIdentity,
};
use crate::py::{
    BlockRelationDefOrLetRelationDef as Block, DefinitionOrValuesRelationDefEtcab6652 as OccDef,
    TableDefOrQueryDefOrSetRelationDefOrValuesRelationDef as View,
};

fn value_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.into(),
    }
}

fn ast_error(error: pietto_ast::ast_nodes::AstError) -> PyError {
    let kind = match error.kind {
        pietto_ast::ast_nodes::AstErrorKind::TypeError => PyErrorKind::TypeError,
        pietto_ast::ast_nodes::AstErrorKind::ValueError => PyErrorKind::ValueError,
    };
    PyError {
        kind,
        message: error.message.to_owned(),
    }
}

/// py: `_project/module_catalog.py:62` (the classes a `ProjectDeclarationOccurrence` holds)
pub const _DEFINITION_TYPES: &[NodeKind] = &[
    NodeKind::SetRelationDef,
    NodeKind::ValuesRelationDef,
    NodeKind::TableFunctionRelationDef,
    NodeKind::UnnestRelationDef,
    NodeKind::TypeDef,
    NodeKind::EnumDef,
    NodeKind::ShapeDef,
    NodeKind::SourceDef,
    NodeKind::TableDef,
    NodeKind::QueryDef,
    NodeKind::ConstraintDef,
    NodeKind::DeriveDef,
    NodeKind::FunctionDef,
    NodeKind::RelationshipTemplate,
    NodeKind::ConstantDef,
    NodeKind::ModelDef,
];

/// py: `_project/module_catalog.py:82`
pub const _SELECT_FIELDS: &[&str] = &[
    "from_clause",
    "where_clause",
    "group_by_clause",
    "select_items",
    "order_by_clause",
    "limit_clause",
    "satisfying_clause",
    "qualify_clause",
    "let_clause",
    "named_windows",
    "join_clauses",
    "distinct_clause",
    "naming_declarations",
    "join_filters",
];

/// The definition an occurrence holds, as a raw node.
pub fn occ_def_raw(definition: &OccDef) -> NodeId {
    match *definition {
        OccDef::Definition(d) => d.raw(),
        OccDef::ValuesRelationDef(id) => id.raw(),
        OccDef::TableFunctionRelationDef(id) => id.raw(),
        OccDef::UnnestRelationDef(id) => id.raw(),
        OccDef::RelationshipTemplate(id) => id.raw(),
        OccDef::ConstantDef(id) => id.raw(),
        OccDef::ModelDef(id) => id.raw(),
    }
}

/// A raw node of one of [`_DEFINITION_TYPES`] (or a `BlockRelationDef`) as an [`OccDef`].
pub fn occ_def_of(ast: &Ast, raw: NodeId) -> Option<OccDef> {
    if let Some(definition) = Definition::of(ast, raw) {
        return Some(OccDef::Definition(definition));
    }
    Some(match ast.kind(raw) {
        NodeKind::ValuesRelationDef => OccDef::ValuesRelationDef(ast.cast(raw)?),
        NodeKind::TableFunctionRelationDef => OccDef::TableFunctionRelationDef(ast.cast(raw)?),
        NodeKind::UnnestRelationDef => OccDef::UnnestRelationDef(ast.cast(raw)?),
        NodeKind::RelationshipTemplate => OccDef::RelationshipTemplate(ast.cast(raw)?),
        NodeKind::ConstantDef => OccDef::ConstantDef(ast.cast(raw)?),
        NodeKind::ModelDef => OccDef::ModelDef(ast.cast(raw)?),
        _ => return None,
    })
}

fn view_occ_def(view: View) -> OccDef {
    match view {
        View::TableDef(id) => OccDef::Definition(Definition::TableDef(id)),
        View::QueryDef(id) => OccDef::Definition(Definition::QueryDef(id)),
        View::SetRelationDef(id) => OccDef::Definition(Definition::SetRelationDef(id)),
        View::ValuesRelationDef(id) => OccDef::ValuesRelationDef(id),
    }
}

/// `parsed.script.definitions`; a callable view (`check._callable_view`) also lists the
/// script's relationship templates, constants and models, every item in (line, column) order.
pub fn script_definitions(ast: &Ast, parsed: &ProjectParsedInput) -> Vec<OccDef> {
    let script = ast.get(parsed.script);
    let mut items: Vec<OccDef> = script
        .definitions
        .iter()
        .map(|d| OccDef::Definition(*d))
        .collect();
    if parsed.callable_view
        && !(script.relationship_templates.is_empty()
            && script.constants.is_empty()
            && script.models.is_empty())
    {
        items.extend(
            script
                .relationship_templates
                .iter()
                .map(|t| OccDef::RelationshipTemplate(*t)),
        );
        items.extend(script.constants.iter().map(|c| OccDef::ConstantDef(*c)));
        items.extend(script.models.iter().map(|m| OccDef::ModelDef(*m)));
        items.sort_by_key(|item| {
            let span = ast
                .node(occ_def_raw(item))
                .span()
                .expect("a definition has a span");
            (span.line, span.column)
        });
    }
    items
}

struct SelectClauses {
    where_clause: Option<Id<pietto_ast::ast_nodes::WhereClause>>,
    group_by_clause: Option<Id<pietto_ast::ast_nodes::GroupByClause>>,
    select_items: Vec<Id<pietto_ast::ast_nodes::SelectItem>>,
    order_by_clause: Option<Id<pietto_ast::ast_nodes::OrderByClause>>,
    limit_clause: Option<Id<pietto_ast::ast_nodes::LimitClause>>,
    satisfying_clause: Option<Id<pietto_ast::ast_nodes::SatisfyingClause>>,
    qualify_clause: Option<Id<pietto_ast::ast_nodes::QualifyClause>>,
    let_clause: Option<Id<pietto_ast::ast_nodes::LetClause>>,
    named_windows: Vec<Id<pietto_ast::ast_nodes::NamedWindowDeclaration>>,
    join_clauses: Vec<Id<JoinClause>>,
    distinct_clause: Option<Id<pietto_ast::ast_nodes::DistinctClause>>,
    naming_declarations: Vec<Id<QueryLetDeclaration>>,
    join_filters: Vec<Id<pietto_ast::ast_nodes::JoinFilterClause>>,
}

macro_rules! clauses_of {
    ($node:expr) => {{
        let n = $node;
        SelectClauses {
            where_clause: n.where_clause,
            group_by_clause: n.group_by_clause,
            select_items: n.select_items.clone(),
            order_by_clause: n.order_by_clause,
            limit_clause: n.limit_clause,
            satisfying_clause: n.satisfying_clause,
            qualify_clause: n.qualify_clause,
            let_clause: n.let_clause,
            named_windows: n.named_windows.clone(),
            join_clauses: n.join_clauses.clone(),
            distinct_clause: n.distinct_clause,
            naming_declarations: n.naming_declarations.clone(),
            join_filters: n.join_filters.clone(),
        }
    }};
}

impl SelectClauses {
    /// `getattr(view, item) is getattr(body, item)` for every field but `from_clause`:
    /// a view shares the body's nodes and tuples, so equal ids stand for `is`.
    fn same(&self, other: &Self) -> bool {
        self.where_clause == other.where_clause
            && self.group_by_clause == other.group_by_clause
            && self.select_items == other.select_items
            && self.order_by_clause == other.order_by_clause
            && self.limit_clause == other.limit_clause
            && self.satisfying_clause == other.satisfying_clause
            && self.qualify_clause == other.qualify_clause
            && self.let_clause == other.let_clause
            && self.named_windows == other.named_windows
            && self.join_clauses == other.join_clauses
            && self.distinct_clause == other.distinct_clause
            && self.naming_declarations == other.naming_declarations
            && self.join_filters == other.join_filters
    }
}

/// py: `_project/module_catalog.py:100`
pub fn _relation_block_view(
    ast: &mut Ast,
    span: Span,
    name: &str,
    kind: ModuleDeclarationKind,
    body: RelationBody,
    parameters: &[Id<QueryParameter>],
) -> Result<View, PyError> {
    match body {
        RelationBody::SetOperationBody(body) if parameters.is_empty() => {
            let node = SetRelationDef {
                span,
                name: name.to_owned(),
                kind,
                body,
            };
            Ok(View::SetRelationDef(
                ast.push_checked(node).map_err(ast_error)?,
            ))
        }
        RelationBody::ValuesBody(body) if parameters.is_empty() => {
            let node = ValuesRelationDef {
                span,
                name: name.to_owned(),
                kind,
                body,
            };
            Ok(View::ValuesRelationDef(
                ast.push_checked(node).map_err(ast_error)?,
            ))
        }
        RelationBody::SelectBody(body) => {
            let from = ast.get(body).from_clause;
            let c = clauses_of!(ast.get(body));
            let from_clause = _from_view(ast, from);
            if kind == ModuleDeclarationKind::Table {
                if !parameters.is_empty() {
                    return Err(value_error("Only an entry query declares parameters."));
                }
                let node = TableDef {
                    span,
                    name: name.to_owned(),
                    from_clause,
                    where_clause: c.where_clause,
                    group_by_clause: c.group_by_clause,
                    select_items: c.select_items,
                    order_by_clause: c.order_by_clause,
                    limit_clause: c.limit_clause,
                    satisfying_clause: c.satisfying_clause,
                    qualify_clause: c.qualify_clause,
                    let_clause: c.let_clause,
                    named_windows: c.named_windows,
                    join_clauses: c.join_clauses,
                    distinct_clause: c.distinct_clause,
                    naming_declarations: c.naming_declarations,
                    join_filters: c.join_filters,
                };
                return Ok(View::TableDef(ast.push_checked(node).map_err(ast_error)?));
            }
            let node = QueryDef {
                span,
                name: name.to_owned(),
                from_clause,
                where_clause: c.where_clause,
                group_by_clause: c.group_by_clause,
                select_items: c.select_items,
                order_by_clause: c.order_by_clause,
                limit_clause: c.limit_clause,
                satisfying_clause: c.satisfying_clause,
                qualify_clause: c.qualify_clause,
                let_clause: c.let_clause,
                named_windows: c.named_windows,
                join_clauses: c.join_clauses,
                distinct_clause: c.distinct_clause,
                naming_declarations: c.naming_declarations,
                join_filters: c.join_filters,
                parameters: parameters.to_vec(),
            };
            Ok(View::QueryDef(ast.push_checked(node).map_err(ast_error)?))
        }
        other => Err(value_error(format!(
            "Unadmitted relation block body: {}",
            other.kind().name()
        ))),
    }
}

/// py: `_project/module_catalog.py:133`
pub fn _from_view(ast: &mut Ast, clause: SelectFrom) -> Id<FromClause> {
    match clause {
        SelectFrom::FromClause(id) => id,
        SelectFrom::TableFunctionFromClause(id) => {
            let source = ast.get(id);
            let node = FromClause {
                span: source.span.clone(),
                source_name: source.binding_name.clone(),
                binding_name: None,
            };
            ast.push(node)
        }
    }
}

/// py: `_project/module_catalog.py:145`
pub fn table_function_input(ast: &Ast, authored: NodeId) -> Option<Id<TableFunctionFromClause>> {
    let body = match ast.kind(authored) {
        NodeKind::BlockRelationDef => {
            ast.get(ast.cast::<pietto_ast::ast_nodes::BlockRelationDef>(authored)?)
                .body
        }
        NodeKind::LetRelationDef => {
            ast.get(ast.cast::<pietto_ast::ast_nodes::LetRelationDef>(authored)?)
                .body
        }
        _ => return None,
    };
    match body {
        RelationBody::SelectBody(body) => match ast.get(body).from_clause {
            SelectFrom::TableFunctionFromClause(clause) => Some(clause),
            SelectFrom::FromClause(_) => None,
        },
        _ => None,
    }
}

/// `written.naming_declarations` of a FROM-based body.
fn naming_declarations(ast: &Ast, body: Body) -> &[Id<QueryLetDeclaration>] {
    match body {
        Body::TableDef(id) => &ast.get(id).naming_declarations,
        Body::QueryDef(id) => &ast.get(id).naming_declarations,
        Body::SelectBody(id) => &ast.get(id).naming_declarations,
    }
}

/// The FROM-based body one authored declaration writes (`BlockRelationDef` reads its body).
fn written_body(ast: &Ast, authored: NodeId) -> Option<Body> {
    let raw = match ast.cast::<pietto_ast::ast_nodes::BlockRelationDef>(authored) {
        Some(block) => ast.get(block).body.raw(),
        None => authored,
    };
    Body::of(ast, raw)
}

/// py: `_project/module_catalog.py:161`
pub fn declaration_unnests(ast: &Ast, authored: NodeId) -> Vec<(i64, Id<QueryLetDeclaration>)> {
    let Some(written) = written_body(ast, authored) else {
        return Vec::new();
    };
    let positions: HashMap<Id<QueryLetDeclaration>, usize> = naming_declarations(ast, written)
        .iter()
        .enumerate()
        .map(|(index, let_)| (*let_, index))
        .collect();
    unnest_lets(ast, written, &BTreeSet::new())
        .into_iter()
        .map(|(let_, _)| (positions[&let_] as i64, let_))
        .collect()
}

/// py: `_project/module_catalog.py:181` (raw nodes: a callable view also holds templates)
pub fn authored_definitions(ast: &Ast, module: &ProjectLogicalModule) -> Vec<NodeId> {
    let parsed = module
        .parsed_input
        .as_ref()
        .expect("an authored module is parsed");
    match parsed.authored_script {
        Some(script) => ast
            .get(script)
            .definitions
            .iter()
            .map(|d| d.raw())
            .collect(),
        None => script_definitions(ast, parsed)
            .iter()
            .map(occ_def_raw)
            .collect(),
    }
}

/// `definition.name` of an occurrence's definition.
pub fn occ_def_name<'a>(ast: &'a Ast, definition: &OccDef) -> Option<&'a str> {
    use pietto_ast::ast_nodes::Node;
    Some(match ast.node(occ_def_raw(definition)) {
        Node::TypeDef(n) => &n.name,
        Node::EnumDef(n) => &n.name,
        Node::ConstraintDef(n) => &n.name,
        Node::DeriveDef(n) => &n.name,
        Node::ShapeDef(n) => &n.name,
        Node::SourceDef(n) => &n.name,
        Node::TableDef(n) => &n.name,
        Node::QueryDef(n) => &n.name,
        Node::SetRelationDef(n) => &n.name,
        Node::BlockRelationDef(n) => &n.name,
        Node::FunctionDef(n) => &n.name,
        Node::ValuesRelationDef(n) => &n.name,
        Node::TableFunctionRelationDef(n) => &n.name,
        Node::UnnestRelationDef(n) => &n.name,
        Node::RelationshipTemplate(n) => &n.name,
        Node::ConstantDef(n) => &n.name,
        Node::ModelDef(n) => &n.name,
        _ => return None,
    })
}

/// py: `_project/module_catalog.py:190`
pub fn _is_relation_block_view(
    ast: &Ast,
    view: &OccDef,
    span: &Span,
    name: &str,
    kind: ModuleDeclarationKind,
    body: RelationBody,
    parameters: &[Id<QueryParameter>],
) -> bool {
    let raw = occ_def_raw(view);
    if ast.node(raw).span() != Some(span) || occ_def_name(ast, view) != Some(name) {
        return false;
    }
    match body {
        RelationBody::SetOperationBody(body) => {
            parameters.is_empty()
                && ast.cast::<SetRelationDef>(raw).is_some_and(|id| {
                    let v = ast.get(id);
                    v.kind == kind && v.body == body
                })
        }
        RelationBody::ValuesBody(body) => {
            parameters.is_empty()
                && ast.cast::<ValuesRelationDef>(raw).is_some_and(|id| {
                    let v = ast.get(id);
                    v.kind == kind && v.body == body
                })
        }
        RelationBody::SelectBody(body) => {
            let b = ast.get(body);
            let from_ok = |from: Id<FromClause>| match b.from_clause {
                SelectFrom::FromClause(id) => from == id,
                SelectFrom::TableFunctionFromClause(id) => {
                    // `view.from_clause == _from_view(body.from_clause)`: dataclass equality
                    let (v, t) = (ast.get(from), ast.get(id));
                    v.span == t.span && v.source_name == t.binding_name && v.binding_name.is_none()
                }
            };
            let expected = clauses_of!(b);
            if kind == ModuleDeclarationKind::Table {
                ast.cast::<TableDef>(raw).is_some_and(|id| {
                    let v = ast.get(id);
                    // `getattr(view, "parameters", ())` is the shared empty tuple
                    clauses_of!(v).same(&expected)
                        && from_ok(v.from_clause)
                        && parameters.is_empty()
                })
            } else {
                ast.cast::<QueryDef>(raw).is_some_and(|id| {
                    let v = ast.get(id);
                    clauses_of!(v).same(&expected)
                        && from_ok(v.from_clause)
                        && v.parameters.as_slice() == parameters
                })
            }
        }
    }
}

/// py: `_project/module_catalog.py:233`
pub fn _block_kind(ast: &Ast, authored: &Block) -> ModuleDeclarationKind {
    match authored {
        Block::BlockRelationDef(id) => ast.get(*id).kind,
        Block::LetRelationDef(_) => ModuleDeclarationKind::Query,
    }
}

fn block_span_name_body(ast: &Ast, authored: &Block) -> (Span, String, RelationBody) {
    match authored {
        Block::BlockRelationDef(id) => {
            let n = ast.get(*id);
            (n.span.clone(), n.name.clone(), n.body)
        }
        Block::LetRelationDef(id) => {
            let n = ast.get(*id);
            (n.span.clone(), n.name.clone(), n.body)
        }
    }
}

/// py: `_project/module_catalog.py:241`
pub fn _block_view_of(ast: &mut Ast, authored: &Block) -> Result<View, PyError> {
    let (span, name, body) = block_span_name_body(ast, authored);
    let kind = _block_kind(ast, authored);
    let parameters = _block_parameters(ast, authored);
    _relation_block_view(ast, span, &name, kind, body, &parameters)
}

/// py: `_project/module_catalog.py:253`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelationReadExpression {
    AnyExpr(Id<pietto_ast::ast_nodes::AnyExpr>),
    CollectRelationExpr(Id<pietto_ast::ast_nodes::CollectRelationExpr>),
    RelationExistsExpr(Id<pietto_ast::ast_nodes::RelationExistsExpr>),
    RelationMembershipExpr(Id<pietto_ast::ast_nodes::RelationMembershipExpr>),
    RelationScalarExpr(Id<pietto_ast::ast_nodes::RelationScalarExpr>),
}
impl RelationReadExpression {
    fn of(ast: &Ast, raw: NodeId) -> Option<Self> {
        Some(match ast.kind(raw) {
            NodeKind::AnyExpr => Self::AnyExpr(ast.cast(raw)?),
            NodeKind::CollectRelationExpr => Self::CollectRelationExpr(ast.cast(raw)?),
            NodeKind::RelationExistsExpr => Self::RelationExistsExpr(ast.cast(raw)?),
            NodeKind::RelationMembershipExpr => Self::RelationMembershipExpr(ast.cast(raw)?),
            NodeKind::RelationScalarExpr => Self::RelationScalarExpr(ast.cast(raw)?),
            _ => return None,
        })
    }
    /// The node.
    pub fn raw(self) -> NodeId {
        match self {
            Self::AnyExpr(id) => id.raw(),
            Self::CollectRelationExpr(id) => id.raw(),
            Self::RelationExistsExpr(id) => id.raw(),
            Self::RelationMembershipExpr(id) => id.raw(),
            Self::RelationScalarExpr(id) => id.raw(),
        }
    }
    /// `read.relation_name`.
    pub fn relation_name(self, ast: &Ast) -> &str {
        match self {
            Self::AnyExpr(id) => &ast.get(id).relation_name,
            Self::CollectRelationExpr(id) => &ast.get(id).relation_name,
            Self::RelationExistsExpr(id) => &ast.get(id).relation_name,
            Self::RelationMembershipExpr(id) => &ast.get(id).relation_name,
            Self::RelationScalarExpr(id) => &ast.get(id).relation_name,
        }
    }
}

/// py: `_project/module_catalog.py:260`
pub const RELATION_READ_EXPRESSIONS: &[NodeKind] = &[
    NodeKind::AnyExpr,
    NodeKind::CollectRelationExpr,
    NodeKind::RelationExistsExpr,
    NodeKind::RelationMembershipExpr,
    NodeKind::RelationScalarExpr,
];

/// py: `_project/module_catalog.py:271`
pub fn relation_read_expressions(ast: &Ast, node: NodeId) -> Vec<RelationReadExpression> {
    let mut found = Vec::new();
    let mut pending = vec![FieldValue::Node(node)];
    while let Some(value) = pending.pop() {
        match value {
            FieldValue::Tuple(items) => pending.extend(items.into_iter().rev()),
            FieldValue::Leaf => {}
            FieldValue::Node(raw) => {
                if let Some(read) = RelationReadExpression::of(ast, raw) {
                    found.push(read);
                }
                pending.extend(ast.fields(raw).into_iter().rev().map(|(_, value)| value));
            }
        }
    }
    found.sort_by_key(|read| {
        let span = ast
            .node(read.raw())
            .span()
            .expect("an expression has a span");
        (span.line, span.column)
    });
    found
}

/// py: `_project/module_catalog.py:301`
pub fn relation_reads(
    ast: &Ast,
    owner: &ProjectDeclarationOccurrence,
) -> Result<Vec<String>, PyError> {
    let raw = occ_def_raw(&owner.definition);
    let reads = |from: Id<FromClause>, joins: &[Id<JoinClause>]| {
        let mut names = Vec::new();
        if table_function_input(ast, owner.authored()).is_none() {
            names.push(ast.get(from).source_name.clone());
        }
        names.extend(
            joins
                .iter()
                .map(|join| ast.get(*join).target_relation_name.clone()),
        );
        names.extend(
            relation_read_expressions(ast, raw)
                .into_iter()
                .map(|read| read.relation_name(ast).to_owned()),
        );
        names
    };
    match owner.definition {
        OccDef::ValuesRelationDef(_) | OccDef::TableFunctionRelationDef(_) => Ok(Vec::new()),
        OccDef::Definition(Definition::SetRelationDef(id)) => {
            let body = ast.get(ast.get(id).body);
            Ok(body
                .operands
                .iter()
                .map(|operand| ast.get(*operand).relation_name.clone())
                .collect())
        }
        OccDef::Definition(Definition::TableDef(id)) => {
            let d = ast.get(id);
            Ok(reads(d.from_clause, &d.join_clauses))
        }
        OccDef::Definition(Definition::QueryDef(id)) => {
            let d = ast.get(id);
            Ok(reads(d.from_clause, &d.join_clauses))
        }
        _ => Err(value_error("Relation reads require a relation body.")),
    }
}

/// py: `_project/module_catalog.py:328`
pub fn _read_ordered(
    ast: &Ast,
    lets: &[Arc<ProjectDeclarationOccurrence>],
) -> Vec<Arc<ProjectDeclarationOccurrence>> {
    let names: Vec<&str> = lets
        .iter()
        .map(|let_| let_.identity.declared_name.as_str())
        .collect();
    let mut unique: HashMap<&str, usize> = HashMap::new();
    for (i, name) in names.iter().enumerate() {
        if names.iter().filter(|other| *other == name).count() == 1 {
            unique.insert(name, i);
        }
    }
    let mut readers: Vec<Vec<usize>> = vec![Vec::new(); lets.len()];
    let mut pending = vec![0usize; lets.len()];
    for (i, let_) in lets.iter().enumerate() {
        // A relation let is a relation view, so it always has reads.
        let reads = relation_reads(ast, let_).expect("a relation let has a relation body");
        let targets: HashSet<usize> = reads
            .iter()
            .filter_map(|name| unique.get(name.as_str()).copied())
            .collect();
        for j in targets {
            if j != i {
                readers[j].push(i);
                pending[i] += 1;
            }
        }
    }
    let mut ready: BinaryHeap<Reverse<usize>> = pending
        .iter()
        .enumerate()
        .filter(|(_, count)| **count == 0)
        .map(|(i, _)| Reverse(i))
        .collect();
    let mut ordered = Vec::new();
    while let Some(Reverse(i)) = ready.pop() {
        ordered.push(i);
        for &reader in &readers[i] {
            pending[reader] -= 1;
            if pending[reader] == 0 {
                ready.push(Reverse(reader));
            }
        }
    }
    let placed: HashSet<usize> = ordered.iter().copied().collect();
    ordered.extend((0..lets.len()).filter(|i| !placed.contains(i)));
    ordered.into_iter().map(|i| lets[i].clone()).collect()
}

/// py: `_project/module_catalog.py:360`
pub fn _block_parameters(ast: &Ast, authored: &Block) -> Vec<Id<QueryParameter>> {
    match authored {
        Block::BlockRelationDef(id) => ast.get(*id).parameters.clone(),
        Block::LetRelationDef(_) => Vec::new(),
    }
}

/// py: `_project/module_catalog.py:369`
///
/// Python compares occurrences without `authored_block` and `unnest`; both follow
/// from the compared fields, so the derived equality agrees.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectDeclarationOccurrence {
    pub identity: Arc<ProjectNominalDeclarationIdentity>,
    pub module_position: i64,
    pub declaration_position: i64,
    pub definition: OccDef,
    pub let_position: Option<i64>,
    pub authored_block: Option<Block>,
    pub table_function: Option<Id<TableFunctionFromClause>>,
    pub unnest: Option<Id<QueryLetDeclaration>>,
    pub unnest_position: Option<i64>,
}
impl ProjectDeclarationOccurrence {
    /// py: line 403
    pub fn block_local(&self) -> bool {
        self.let_position.is_some() || self.table_function.is_some() || self.unnest.is_some()
    }
    /// A compiler-generated layer inside a table walk. The written let itself has
    /// an ordinary name and cannot use the private prefix.
    pub fn is_walk_layer(&self) -> bool {
        self.let_position.is_some()
            && self
                .identity
                .declared_name
                .starts_with(pietto_ast::syntax_admission::WALK_PREFIX)
    }
    /// py: line 414: the exact source node this occurrence was built from.
    pub fn authored(&self) -> NodeId {
        if let Some(clause) = self.table_function {
            return clause.raw();
        }
        if let Some(let_) = self.unnest {
            return let_.raw();
        }
        match self.authored_block {
            None => occ_def_raw(&self.definition),
            Some(Block::BlockRelationDef(id)) => id.raw(),
            Some(Block::LetRelationDef(id)) => id.raw(),
        }
    }
    /// py: line 434
    pub fn source_order(&self) -> (i64, i64, bool, i64) {
        (
            self.module_position,
            self.declaration_position,
            self.let_position.is_none(),
            self.let_position.unwrap_or(0),
        )
    }
    /// py: line 444 (the `TypeError`s are Rust types, but for the definition class)
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.module_position < 0 {
            return Err(value_error(
                "Declaration occurrence module position must be non-negative.",
            ));
        }
        if self.declaration_position < 0 {
            return Err(value_error(
                "Declaration occurrence position must be non-negative.",
            ));
        }
        let raw = occ_def_raw(&self.definition);
        if !_DEFINITION_TYPES.contains(&ast.kind(raw)) {
            return Err(PyError {
                kind: PyErrorKind::TypeError,
                message: "Declaration occurrence requires a top-level definition.".to_owned(),
            });
        }
        let (namespace, declaration_kind) = _classify_project_definition(ast, &self.definition);
        if namespace != self.identity.namespace
            || declaration_kind != self.identity.declaration_kind
            || occ_def_name(ast, &self.definition) != Some(self.identity.declared_name.as_str())
        {
            return Err(value_error(
                "Declaration occurrence must match its nominal identity.",
            ));
        }
        let block = self.authored_block.clone();
        if self.unnest.is_some()
            || self.unnest_position.is_some()
            || matches!(self.definition, OccDef::UnnestRelationDef(_))
        {
            let exact = match self.definition {
                OccDef::UnnestRelationDef(id) => Some(ast.get(id).source) == self.unnest,
                _ => false,
            };
            if !exact
                || !self.unnest_position.is_some_and(|p| p >= 0)
                || block.is_some()
                || self.let_position.is_some()
                || self.table_function.is_some()
            {
                return Err(value_error("Unnest occurrence requires its exact let."));
            }
            return Ok(());
        }
        if self.table_function.is_some()
            || matches!(self.definition, OccDef::TableFunctionRelationDef(_))
        {
            let exact = match self.definition {
                OccDef::TableFunctionRelationDef(id) => {
                    Some(ast.get(id).source) == self.table_function
                }
                _ => false,
            };
            if !exact || block.is_some() || self.let_position.is_some_and(|p| p < 0) {
                return Err(value_error(
                    "Table-function occurrence requires its exact FROM input.",
                ));
            }
            return Ok(());
        }
        if let Some(position) = self.let_position
            && (position < 0
                || !matches!(block, Some(Block::LetRelationDef(_)))
                || declaration_kind != ProjectSymbolKind::Query)
        {
            return Err(value_error(
                "Let occurrence requires its exact let declaration.",
            ));
        }
        if let Some(block) = block {
            let kind_ok = matches!(
                (&block, self.let_position),
                (Block::BlockRelationDef(_), None) | (Block::LetRelationDef(_), Some(_))
            );
            let (span, name, body) = block_span_name_body(ast, &block);
            if !kind_ok
                || !_is_relation_block_view(
                    ast,
                    &self.definition,
                    &span,
                    &name,
                    _block_kind(ast, &block),
                    body,
                    &_block_parameters(ast, &block),
                )
            {
                return Err(value_error(
                    "Block occurrence must present its authored body.",
                ));
            }
        }
        Ok(())
    }
}

/// py: `_project/module_catalog.py:520`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleCatalog {
    pub module: Arc<ProjectLogicalModule>,
    pub occurrences: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub lets: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub table_functions: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub unnests: Vec<Arc<ProjectDeclarationOccurrence>>,
    /// Rust only: `relation_owners`, computed once built, since it reads the AST.
    pub _relation_owners: Vec<Arc<ProjectDeclarationOccurrence>>,
}
impl ProjectModuleCatalog {
    /// py: line 529
    pub fn __post_init__(&self, ast: &Ast) -> Result<(), PyError> {
        if self.module.compilation_mode != ProjectCompilationMode::ExplicitModules {
            return Err(value_error("Module catalog requires explicit-module mode."));
        }
        let Some(parsed) = &self.module.parsed_input else {
            return Err(value_error(
                "Module catalog requires a parsed logical module.",
            ));
        };
        let definitions = script_definitions(ast, parsed);
        if self.occurrences.len() != definitions.len() {
            return Err(value_error(
                "Module catalog must retain every local definition.",
            ));
        }
        let owned = |o: &ProjectDeclarationOccurrence, position: usize| {
            o.identity.module_path == self.module.path
                && o.module_position == self.module.position
                && o.declaration_position == position as i64
        };
        for (position, (occurrence, definition)) in
            self.occurrences.iter().zip(&definitions).enumerate()
        {
            if !owned(occurrence, position)
                || occurrence.let_position.is_some()
                || occurrence.authored() != occ_def_raw(definition)
            {
                return Err(value_error(
                    "Module catalog occurrences must match source-ordered definitions.",
                ));
            }
        }
        let blocks: Vec<Option<Id<pietto_ast::ast_nodes::BlockRelationDef>>> = definitions
            .iter()
            .map(|d| ast.cast(occ_def_raw(d)))
            .collect();
        let mut expected_lets: Vec<(usize, usize, NodeId)> = Vec::new();
        for (position, block) in blocks.iter().enumerate() {
            if let Some(block) = block {
                for (i, l) in ast.get(*block).let_relations.iter().enumerate() {
                    expected_lets.push((position, i, l.raw()));
                }
            }
        }
        if self.lets.len() != expected_lets.len() {
            return Err(value_error(
                "Module catalog must retain every relation let.",
            ));
        }
        for (occurrence, (position, let_position, let_)) in self.lets.iter().zip(&expected_lets) {
            if !owned(occurrence, *position)
                || occurrence.let_position != Some(*let_position as i64)
                || occurrence.authored() != *let_
            {
                return Err(value_error(
                    "Module catalog lets must match source-ordered lets.",
                ));
            }
        }
        let mut expected_functions = Vec::new();
        for (position, block) in blocks.iter().enumerate() {
            let mut authored: Vec<(Option<i64>, NodeId)> = match block {
                Some(block) => ast
                    .get(*block)
                    .let_relations
                    .iter()
                    .enumerate()
                    .map(|(i, l)| (Some(i as i64), l.raw()))
                    .collect(),
                None => Vec::new(),
            };
            authored.push((None, occ_def_raw(&definitions[position])));
            for (let_position, node) in authored {
                if let Some(clause) = table_function_input(ast, node) {
                    expected_functions.push((position, let_position, clause));
                }
            }
        }
        if self.table_functions.len() != expected_functions.len() {
            return Err(value_error(
                "Module catalog must retain every table-function input.",
            ));
        }
        for (occurrence, (position, let_position, clause)) in
            self.table_functions.iter().zip(&expected_functions)
        {
            if !owned(occurrence, *position)
                || occurrence.let_position != *let_position
                || occurrence.table_function != Some(*clause)
            {
                return Err(value_error(
                    "Module catalog table functions must match their FROM inputs.",
                ));
            }
        }
        let mut expected_unnests: Vec<(usize, i64, Id<QueryLetDeclaration>)> = Vec::new();
        for (position, authored) in authored_definitions(ast, &self.module)
            .into_iter()
            .enumerate()
        {
            for (i, l) in declaration_unnests(ast, authored) {
                expected_unnests.push((position, i, l));
            }
        }
        if self.unnests.len() != expected_unnests.len() {
            return Err(value_error("Module catalog must retain every Unnest let."));
        }
        for (occurrence, (position, unnest_position, let_)) in
            self.unnests.iter().zip(&expected_unnests)
        {
            if !owned(occurrence, *position)
                || occurrence.unnest_position != Some(*unnest_position)
                || occurrence.unnest != Some(*let_)
            {
                return Err(value_error("Module catalog Unnests must match their lets."));
            }
        }
        Ok(())
    }
    /// py: line 633
    pub fn relation_owners(&self) -> Vec<Arc<ProjectDeclarationOccurrence>> {
        self._relation_owners.clone()
    }
    fn compute_relation_owners(&self, ast: &Ast) -> Vec<Arc<ProjectDeclarationOccurrence>> {
        if self.lets.is_empty() && self.table_functions.is_empty() && self.unnests.is_empty() {
            return self.occurrences.clone();
        }
        let mut lets_by_position: HashMap<i64, Vec<Arc<ProjectDeclarationOccurrence>>> =
            HashMap::new();
        for let_ in &self.lets {
            lets_by_position
                .entry(let_.declaration_position)
                .or_default()
                .push(let_.clone());
        }
        let functions: HashMap<(i64, Option<i64>), &Arc<ProjectDeclarationOccurrence>> = self
            .table_functions
            .iter()
            .map(|item| ((item.declaration_position, item.let_position), item))
            .collect();
        let with_function = |reader: &Arc<ProjectDeclarationOccurrence>,
                             let_position: Option<i64>| {
            let mut owners: Vec<Arc<ProjectDeclarationOccurrence>> = Vec::new();
            if let Some(function) = functions.get(&(reader.declaration_position, let_position)) {
                owners.push((*function).clone());
            }
            if let_position.is_none() {
                owners.extend(
                    self.unnests
                        .iter()
                        .filter(|item| item.declaration_position == reader.declaration_position)
                        .cloned(),
                );
            }
            owners.push(reader.clone());
            owners
        };
        let mut owners = Vec::new();
        for occurrence in &self.occurrences {
            let lets = lets_by_position
                .get(&occurrence.declaration_position)
                .map_or(&[][..], Vec::as_slice);
            for let_ in _read_ordered(ast, lets) {
                owners.extend(with_function(&let_, let_.let_position));
            }
            owners.extend(with_function(occurrence, None));
        }
        owners
    }
    /// py: line 685
    pub fn find_table_function(
        &self,
        ast: &Ast,
        reader: &ProjectDeclarationOccurrence,
    ) -> Result<Option<Arc<ProjectDeclarationOccurrence>>, PyError> {
        let Some(clause) = table_function_input(ast, reader.authored()) else {
            return Ok(None);
        };
        let matches: Vec<_> = self
            .table_functions
            .iter()
            .filter(|item| item.table_function == Some(clause))
            .collect();
        if matches.len() != 1 {
            return Err(value_error(
                "Table-function input requires one exact occurrence.",
            ));
        }
        Ok(Some(matches[0].clone()))
    }
    /// py: line 700
    pub fn find_unnest(
        &self,
        ast: &Ast,
        owner: &ProjectDeclarationOccurrence,
        join: Id<JoinClause>,
    ) -> Option<Arc<ProjectDeclarationOccurrence>> {
        if owner.block_local()
            || owner.identity.module_path != self.module.path
            || self.unnests.is_empty()
        {
            return None;
        }
        let authored = authored_definitions(ast, &self.module)[owner.declaration_position as usize];
        let body = written_body(ast, authored)?;
        let joins: HashMap<Id<QueryLetDeclaration>, Vec<Id<JoinClause>>> =
            unnest_lets(ast, body, &BTreeSet::new())
                .into_iter()
                .collect();
        let span = &ast.get(join).span;
        let matches: Vec<_> = self
            .unnests
            .iter()
            .filter(|item| {
                item.declaration_position == owner.declaration_position
                    && item
                        .unnest
                        .and_then(|let_| joins.get(&let_))
                        .is_some_and(|written| {
                            written
                                .iter()
                                .any(|candidate| &ast.get(*candidate).span == span)
                        })
            })
            .collect();
        if matches.len() > 1 {
            // Python's ValueError: unreachable, a JOIN targets one let name.
            panic!("One JOIN reads at most one Unnest occurrence.");
        }
        matches.first().map(|item| (*item).clone())
    }
    /// py: line 736
    pub fn find_lets(&self, declaration_position: i64) -> Vec<Arc<ProjectDeclarationOccurrence>> {
        self.lets
            .iter()
            .filter(|let_| let_.declaration_position == declaration_position)
            .cloned()
            .collect()
    }
    /// py: line 746
    pub fn module_path(&self) -> pyvalue::PyStr {
        self.module.path.clone()
    }
    /// py: line 751
    pub fn find_namespace_name(
        &self,
        namespace: ProjectSymbolNamespace,
        declared_name: &str,
    ) -> Vec<Arc<ProjectDeclarationOccurrence>> {
        self.occurrences
            .iter()
            .filter(|o| {
                o.identity.namespace == namespace && o.identity.declared_name == declared_name
            })
            .cloned()
            .collect()
    }
}

/// py: `_project/module_catalog.py:771`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectModuleCatalogSet {
    pub catalogs: Vec<Arc<ProjectModuleCatalog>>,
    // What a scan of `catalogs` finds for each module path and each identity, in its order.
    _catalogs_by_path: BTreeMap<pyvalue::PyStr, Vec<Arc<ProjectModuleCatalog>>>,
    _occurrences_by_identity:
        BTreeMap<Arc<ProjectNominalDeclarationIdentity>, Vec<Arc<ProjectDeclarationOccurrence>>>,
}
impl ProjectModuleCatalogSet {
    /// native: the set of `catalogs`, with the lookups of `find_module_path` and `find_identity`.
    pub fn new(catalogs: Vec<Arc<ProjectModuleCatalog>>) -> Self {
        let mut catalogs_by_path: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut occurrences_by_identity: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for catalog in &catalogs {
            catalogs_by_path
                .entry(catalog.module_path())
                .or_default()
                .push(catalog.clone());
            for occurrence in &catalog.occurrences {
                occurrences_by_identity
                    .entry(occurrence.identity.clone())
                    .or_default()
                    .push(occurrence.clone());
            }
        }
        Self {
            catalogs,
            _catalogs_by_path: catalogs_by_path,
            _occurrences_by_identity: occurrences_by_identity,
        }
    }
    /// py: line 776
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let mut module_paths = HashSet::new();
        for (position, catalog) in self.catalogs.iter().enumerate() {
            if catalog.module.position != position as i64 {
                return Err(value_error(
                    "Project module catalogs must retain selected-input order.",
                ));
            }
            if !module_paths.insert(catalog.module_path()) {
                return Err(value_error("Project module catalog paths must be unique."));
            }
        }
        Ok(())
    }
    /// py: line 793
    pub fn find_identity(
        &self,
        identity: &ProjectNominalDeclarationIdentity,
    ) -> Vec<Arc<ProjectDeclarationOccurrence>> {
        self._occurrences_by_identity
            .get(identity)
            .cloned()
            .unwrap_or_default()
    }
    /// py: line 808
    pub fn find_module_path(&self, module_path: &pyvalue::PyStr) -> Vec<Arc<ProjectModuleCatalog>> {
        if ProjectModuleIdentity::new(module_path).is_err() {
            return Vec::new();
        }
        self._catalogs_by_path
            .get(module_path)
            .cloned()
            .unwrap_or_default()
    }
}

fn identity(
    module: &ProjectLogicalModule,
    namespace: ProjectSymbolNamespace,
    kind: ProjectSymbolKind,
    name: &str,
) -> Result<Arc<ProjectNominalDeclarationIdentity>, PyError> {
    Ok(Arc::new(ProjectNominalDeclarationIdentity::new(
        &module.path,
        namespace,
        kind,
        name,
    )?))
}

fn checked(
    ast: &Ast,
    occurrence: ProjectDeclarationOccurrence,
) -> Result<Arc<ProjectDeclarationOccurrence>, PyError> {
    occurrence.__post_init__(ast)?;
    Ok(Arc::new(occurrence))
}

/// py: `_project/module_catalog.py:820`
pub fn _build_project_module_catalog_set(
    ast: &mut Ast,
    modules: &[Arc<ProjectLogicalModule>],
) -> Result<Arc<ProjectModuleCatalogSet>, PyError> {
    use ProjectSymbolKind::Query;
    use ProjectSymbolNamespace::Relation;
    let mut catalogs = Vec::new();
    let mut module_paths = HashSet::new();
    for (module_position, module) in modules.iter().enumerate() {
        if module.compilation_mode != ProjectCompilationMode::ExplicitModules {
            return Err(value_error(
                "Project module catalog builder rejects legacy modules.",
            ));
        }
        if module.position != module_position as i64 {
            return Err(value_error(
                "Project module catalog builder requires contiguous module positions.",
            ));
        }
        if module_paths.contains(&module.path) {
            return Err(value_error(
                "Project module catalog builder rejects duplicate paths.",
            ));
        }
        let Some(parsed) = &module.parsed_input else {
            return Err(value_error(
                "Project module catalog builder requires every module to be parsed.",
            ));
        };
        module_paths.insert(&module.path);

        let (mut occurrences, mut lets, mut functions, mut unnests) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let written = authored_definitions(ast, module);
        for (declaration_position, definition) in
            script_definitions(ast, parsed).into_iter().enumerate()
        {
            let position = declaration_position as i64;
            for (unnest_position, let_) in declaration_unnests(ast, written[declaration_position]) {
                let l = ast.get(let_);
                let (span, name) = (l.span.clone(), l.name.clone());
                let kind = ModuleDeclarationKind::Query;
                let view = ast
                    .push_checked(UnnestRelationDef {
                        span,
                        name: name.clone(),
                        kind,
                        source: let_,
                    })
                    .map_err(ast_error)?;
                unnests.push(checked(
                    ast,
                    ProjectDeclarationOccurrence {
                        identity: identity(module, Relation, Query, &name)?,
                        module_position: module.position,
                        declaration_position: position,
                        definition: OccDef::UnnestRelationDef(view),
                        let_position: None,
                        authored_block: None,
                        table_function: None,
                        unnest: Some(let_),
                        unnest_position: Some(unnest_position),
                    },
                )?);
            }
            let block = match definition {
                OccDef::Definition(Definition::BlockRelationDef(id)) => Some(id),
                _ => None,
            };
            let view = match block {
                None => definition,
                Some(id) => view_occ_def(_block_view_of(ast, &Block::BlockRelationDef(id))?),
            };
            let (namespace, declaration_kind) = _classify_project_definition(ast, &view);
            let name = occ_def_name(ast, &view)
                .expect("a definition has a name")
                .to_owned();
            occurrences.push(checked(
                ast,
                ProjectDeclarationOccurrence {
                    identity: identity(module, namespace, declaration_kind, &name)?,
                    module_position: module.position,
                    declaration_position: position,
                    definition: view,
                    let_position: None,
                    authored_block: block.map(Block::BlockRelationDef),
                    table_function: None,
                    unnest: None,
                    unnest_position: None,
                },
            )?);
            let block_lets = block
                .map(|id| ast.get(id).let_relations.clone())
                .unwrap_or_default();
            let mut authored: Vec<(Option<i64>, Option<NodeId>)> = block_lets
                .iter()
                .enumerate()
                .map(|(i, l)| (Some(i as i64), Some(l.raw())))
                .collect();
            authored.push((None, block.map(Id::raw)));
            for (let_position, node) in authored {
                let Some(clause) = node.and_then(|node| table_function_input(ast, node)) else {
                    continue;
                };
                let c = ast.get(clause);
                let (span, binding) = (c.span.clone(), c.binding_name.clone());
                let view = ast
                    .push_checked(TableFunctionRelationDef {
                        span,
                        name: binding.clone(),
                        kind: ModuleDeclarationKind::Query,
                        source: clause,
                    })
                    .map_err(ast_error)?;
                functions.push(checked(
                    ast,
                    ProjectDeclarationOccurrence {
                        identity: identity(module, Relation, Query, &binding)?,
                        module_position: module.position,
                        declaration_position: position,
                        definition: OccDef::TableFunctionRelationDef(view),
                        let_position,
                        authored_block: None,
                        table_function: Some(clause),
                        unnest: None,
                        unnest_position: None,
                    },
                )?);
            }
            for (let_position, let_) in block_lets.into_iter().enumerate() {
                let name = ast.get(let_).name.clone();
                let view = view_occ_def(_block_view_of(ast, &Block::LetRelationDef(let_))?);
                lets.push(checked(
                    ast,
                    ProjectDeclarationOccurrence {
                        identity: identity(module, Relation, Query, &name)?,
                        module_position: module.position,
                        declaration_position: position,
                        definition: view,
                        let_position: Some(let_position as i64),
                        authored_block: Some(Block::LetRelationDef(let_)),
                        table_function: None,
                        unnest: None,
                        unnest_position: None,
                    },
                )?);
            }
        }
        let mut catalog = ProjectModuleCatalog {
            module: module.clone(),
            occurrences,
            lets,
            table_functions: functions,
            unnests,
            _relation_owners: Vec::new(),
        };
        catalog.__post_init__(ast)?;
        catalog._relation_owners = catalog.compute_relation_owners(ast);
        catalogs.push(Arc::new(catalog));
    }
    let set = ProjectModuleCatalogSet::new(catalogs);
    set.__post_init__()?;
    Ok(Arc::new(set))
}
