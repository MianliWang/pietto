//! `pietto/_syntax_admission.py`: the pre-admission gate for parsed forms
//! whose semantics are not yet available.
//!
//! Here: the AST readers other modules call (`unnest_lets`,
//! `unnest_source_inputs`, `admitted_header`, `explicit_modules_admits`,
//! `UNNEST_JOIN_KINDS`), the closed message tables and the gate itself
//! (`nested_relation_syntax_diagnostics`, `now_position_diagnostics`,
//! `unadmitted_syntax_diagnostics`, `source_order`), which reads `semantic`
//! through the [`SemanticHooks`] port (crate-dag 4.2).
//! `modern_spelling_diagnostics` and its helpers read the parse tree and are
//! called only by `parser_api`, so lane `syntax` ports them beside its tree.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation, sentence};
use pietto_diag::python_words::{Kind, suggestion, text_literal, way};

use crate::ast_nodes::{
    Ast, AuthoredJoinKind, BlockRelationDef, CallExpr, CollectRelationExpr, ConstantDef,
    Definition, Expr, FieldValue, FromClause, Id, JoinClause, LetBinding, LetRelationDef,
    LiteralValue, ModelDef, ModuleDeclarationKind, NameOrDotted, NamedWindowDeclaration, NodeId,
    NodeKind, QueryDef, QueryLetDeclaration, QueryParameter, RelationBody, RelationMembershipExpr,
    RelationshipMetadata, Script, SelectBody, SelectFrom, SelectItem, Span, TableDef,
    TableFunctionFromClause, WindowExpr, category,
};

macro_rules! explicit_modules {
    () => {
        "EXPLICIT_MODULES projects (schema version 2)"
    };
}

macro_rules! in_body {
    () => {
        concat!("inside a FROM-based relation body in ", explicit_modules!())
    };
}

/// `_UNADMITTED`: one closed `(code, message)` per approved family, in
/// planned unlock order. The messages hold in single-file, `LEGACY_FLAT` and
/// `PACKAGE_ROOT` checks and in an `EXPLICIT_MODULES` project, which still
/// gates the positions they name.
pub const UNADMITTED: [(NodeKind, &str, &str); 10] = [
    (
        NodeKind::LetRelationDef,
        "PIE-S2345",
        concat!(
            "Relation let declarations are available only in ",
            explicit_modules!(),
            "."
        ),
    ),
    (
        NodeKind::QueryParameter,
        "PIE-S2346",
        concat!(
            "Query header parameters are available only in ",
            explicit_modules!(),
            ", on a query that reads a relation with FROM and has no relation let reading a table function."
        ),
    ),
    (
        NodeKind::ValuesBody,
        "PIE-S2347",
        concat!(
            "Typed VALUES bodies are available only in ",
            explicit_modules!(),
            "."
        ),
    ),
    (
        NodeKind::RelationScalarExpr,
        "PIE-S2348",
        concat!("Scalar relation reads are available only ", in_body!(), "."),
    ),
    (
        NodeKind::RelationExistsExpr,
        "PIE-S2349",
        concat!("EXISTS relation reads are available only ", in_body!(), "."),
    ),
    (
        NodeKind::RelationMembershipExpr,
        "PIE-S2350",
        concat!("IN relation reads are available only ", in_body!(), "."),
    ),
    (
        NodeKind::CaptureClause,
        "PIE-S2351",
        concat!(
            "Capture lines are available only in ",
            explicit_modules!(),
            "."
        ),
    ),
    (
        NodeKind::TableFunctionFromClause,
        "PIE-S2352",
        concat!(
            "Table-function FROM inputs are available only in ",
            explicit_modules!(),
            "."
        ),
    ),
    (
        NodeKind::FunctionDef,
        "PIE-S2379",
        concat!(
            "Inline `def` functions are available only in single files and ",
            explicit_modules!(),
            "."
        ),
    ),
    (
        NodeKind::GroupingSets,
        "PIE-S2319",
        concat!(
            "Subtotals (`rollup`, `cube` and `grouping sets` in `group by`) are available only in \
             single files and ",
            explicit_modules!(),
            "."
        ),
    ),
];

/// `_LEGACY_JOIN`: the retired relationship JOIN forms, which only the
/// private legacy reader or a hand-built AST still carries.
pub const LEGACY_JOIN: (&str, &str) = (
    "PIE-S2378",
    "A JOIN with `as`, `from` or `via` is retired; name the input with `let alias = relation`, then write \
     `inner join alias on predicate` or another JOIN kind.",
);

/// `_LEGACY_RELATIONSHIP`.
pub const LEGACY_RELATIONSHIP: (&str, &str) = (
    "PIE-S2378",
    "Source-bound relationship metadata is retired; declare a shape-typed `relationship Name(role: Shape, ...):` \
     predicate and call it in a JOIN's `on`.",
);

/// `_EXPLICIT_MODULES_ADMITTED`: families whose semantics exist only for
/// `EXPLICIT_MODULES` projects.
const EXPLICIT_MODULES_ADMITTED: [NodeKind; 9] = [
    NodeKind::LetRelationDef,
    NodeKind::ValuesBody,
    NodeKind::TableFunctionFromClause,
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
    NodeKind::CaptureClause,
    NodeKind::FunctionDef,
    NodeKind::GroupingSets,
];

/// `_BODY_ONLY`: expression families admitted only inside a FROM-based
/// relation body; in a shape, constraint, type argument or VALUES row they
/// stay gated.
pub const BODY_ONLY: [NodeKind; 3] = [
    NodeKind::RelationExistsExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
];

/// `_MAX_RELATION_LETS` (D70.07): one table or query declares at most this
/// many relation lets.
pub const MAX_RELATION_LETS: usize = 64;

/// Only the parser can introduce a local in this namespace. Record its
/// identity before lowering replaces local names with resolved symbols.
pub const WALK_PREFIX: &str = "$walk$";

/// The private columns of a walk over tables: the source of an edge, and the
/// distance at which each seed starts. They take no name from the author.
pub const EDGE_KEY: &str = "$edge_key";
pub const WALK_START: &str = "$start";

/// A graph key is one scalar or a flat tuple.
pub const MAX_VERTEX_COMPONENTS: usize = 4;

/// The most steps of a walk over tables that has a limit.
pub const MAX_SOURCE_STEPS: usize = 12;

/// A recursive row contains a vertex followed by an edge key of the
/// same width. A distance calculation adds one final Int. The step input
/// has the one at which the walk ends, and each visit one more than the
/// visit before. A walk with a limit runs from 0 to the limit. One without
/// runs from 1 less the number of reached vertices to 0.
#[must_use]
pub const fn recursive_width(columns: usize) -> Option<usize> {
    if columns >= 2 && columns <= 2 * MAX_VERTEX_COMPONENTS + 1 {
        Some(columns / 2)
    } else {
        None
    }
}

/// A generated layer has the span of a recursive clause inside exactly one
/// written let of the same block. This is for display only, never resolution.
#[must_use]
pub fn recursive_let_owner<'a>(
    ast: &'a Ast,
    block: &BlockRelationDef,
    span: &Span,
) -> Option<&'a LetRelationDef> {
    if span.occurrence == 0 {
        return None;
    }
    let mut owners = block
        .let_relations
        .iter()
        .map(|&id| ast.get(id))
        .filter(|item| {
            let outer = &item.span;
            outer.occurrence == 0
                && outer.path == span.path
                && (outer.line, outer.column) <= (span.line, span.column)
                && (span.end_line, span.end_column) <= (outer.end_line, outer.end_column)
        });
    let owner = owners.next()?;
    owners.next().is_none().then_some(owner)
}

/// Keep the expansion budget and one diagnostic per excess relation.
pub fn excess_relation_lets<'a>(
    ast: &'a Ast,
    block: &'a BlockRelationDef,
) -> impl Iterator<Item = Arc<Diagnostic>> + 'a {
    block
        .let_relations
        .iter()
        .enumerate()
        .skip(MAX_RELATION_LETS)
        .map(|(index, &id)| {
            let span = &ast.get(id).span;
            let message =
                format!("A table or query declares at most {MAX_RELATION_LETS} relation lets.");
            if let Some(owner) = recursive_let_owner(ast, block, span) {
                // Layers of one let share a location. Their distinct positions
                // keep project diagnostic deduplication from erasing them.
                let detail = format!(
                    "{message} Expanding {} adds relation let {}.",
                    owner.name,
                    index + 1
                );
                diagnostic("PIE-S2357", &detail, &owner.span, None)
            } else {
                diagnostic("PIE-S2357", &message, span, None)
            }
        })
}

/// `explicit_modules_admits`: whether `EXPLICIT_MODULES` admits one gated
/// family.
#[must_use]
pub fn explicit_modules_admits(kind: NodeKind) -> bool {
    EXPLICIT_MODULES_ADMITTED.contains(&kind)
}

category! {
    /// `TableDef | QueryDef | SelectBody` (`_BODIES`): a FROM-based body.
    Body { TableDef, QueryDef, SelectBody }
}

impl Body {
    fn naming_declarations(self, ast: &Ast) -> &[Id<QueryLetDeclaration>] {
        match self {
            Self::TableDef(id) => &ast.get(id).naming_declarations,
            Self::QueryDef(id) => &ast.get(id).naming_declarations,
            Self::SelectBody(id) => &ast.get(id).naming_declarations,
        }
    }

    fn named_windows(self, ast: &Ast) -> &[Id<NamedWindowDeclaration>] {
        match self {
            Self::TableDef(id) => &ast.get(id).named_windows,
            Self::QueryDef(id) => &ast.get(id).named_windows,
            Self::SelectBody(id) => &ast.get(id).named_windows,
        }
    }

    fn join_clauses(self, ast: &Ast) -> &[Id<JoinClause>] {
        match self {
            Self::TableDef(id) => &ast.get(id).join_clauses,
            Self::QueryDef(id) => &ast.get(id).join_clauses,
            Self::SelectBody(id) => &ast.get(id).join_clauses,
        }
    }

    /// The names a body's ORDER BY and GROUP BY keys spell as a bare name,
    /// each with the position `now_position_diagnostics` gives it.
    fn key_positions(self, ast: &Ast) -> HashMap<String, &'static str> {
        let (ordered, grouped) = match self {
            Self::TableDef(id) => (ast.get(id).order_by_clause, ast.get(id).group_by_clause),
            Self::QueryDef(id) => (ast.get(id).order_by_clause, ast.get(id).group_by_clause),
            Self::SelectBody(id) => (ast.get(id).order_by_clause, ast.get(id).group_by_clause),
        };
        let mut keys = HashMap::new();
        for &item in ordered.map_or(&[][..], |id| &ast.get(id).items) {
            if let Expr::NameExpr(name) = ast.get(item).expression {
                keys.insert(ast.get(name).name.clone(), "order_by_clause");
            }
        }
        for &item in grouped.map_or(&[][..], |id| &ast.get(id).items) {
            if let NameOrDotted::NameExpr(name) = ast.get(item).key {
                keys.insert(ast.get(name).name.clone(), "group_key");
            }
        }
        keys
    }

    fn input(self, ast: &Ast) -> SelectFrom {
        match self {
            Self::TableDef(id) => ast.get(id).from_clause.into(),
            Self::QueryDef(id) => ast.get(id).from_clause.into(),
            Self::SelectBody(id) => ast.get(id).from_clause,
        }
    }
}

/// `_EXISTENCE_JOIN_KINDS`.
const EXISTENCE_JOIN_KINDS: [AuthoredJoinKind; 2] =
    [AuthoredJoinKind::Semi, AuthoredJoinKind::Anti];

/// `UNNEST_JOIN_KINDS` (D71.04): the JOIN kinds of an Unnest; D-S05-2: those
/// of a JOIN whose binding an Unnest argument may read.
pub const UNNEST_JOIN_KINDS: [AuthoredJoinKind; 3] = [
    AuthoredJoinKind::Cross,
    AuthoredJoinKind::Inner,
    AuthoredJoinKind::Left,
];

/// `unnest_lets` (D71.02): each `let o = unnest(binding.field)` of one
/// relation body that a later named JOIN of the same body targets, with
/// every such JOIN in source order. A module defining its own `unnest`,
/// which `user_functions` names, keeps the ordinary call; a project script
/// needs no names, since the project inlined every call of a module's `def`
/// before reading it. A let whose name the body declares twice never
/// qualifies. A SEMI or ANTI JOIN, which only a lowered `[not] any(...)`
/// writes, reads its name as a relation and is never an Unnest JOIN.
#[must_use]
pub fn unnest_lets(
    ast: &Ast,
    body: Body,
    user_functions: &BTreeSet<String>,
) -> Vec<(Id<QueryLetDeclaration>, Vec<Id<JoinClause>>)> {
    if user_functions.contains("unnest") {
        return Vec::new();
    }
    let names: Vec<&str> = body
        .naming_declarations(ast)
        .iter()
        .map(|id| ast.get(*id).name.as_str())
        .chain(
            body.named_windows(ast)
                .iter()
                .map(|id| ast.get(*id).name.as_str()),
        )
        .collect();
    let mut found = Vec::new();
    for &let_id in body.naming_declarations(ast) {
        let declaration = ast.get(let_id);
        if !is_unnest_call(ast, declaration.expression)
            || names
                .iter()
                .filter(|name| **name == declaration.name)
                .count()
                != 1
        {
            continue;
        }
        let position = (declaration.span.line, declaration.span.column);
        let joins: Vec<Id<JoinClause>> = body
            .join_clauses(ast)
            .iter()
            .copied()
            .filter(|id| {
                let join = ast.get(*id);
                join.uses_named_input
                    && !EXISTENCE_JOIN_KINDS.contains(&join.kind)
                    && join.target_relation_name == declaration.name
                    && (join.span.line, join.span.column) > position
            })
            .collect();
        if !joins.is_empty() {
            found.push((let_id, joins));
        }
    }
    found
}

/// `unnest(binding.field)`: one call of the bare name `unnest` with one
/// two-part dotted argument.
fn is_unnest_call(ast: &Ast, expression: Expr) -> bool {
    let Expr::CallExpr(call) = expression else {
        return false;
    };
    let call = ast.get(call);
    let NameOrDotted::NameExpr(callee) = call.callee else {
        return false;
    };
    matches!(call.arguments.as_slice(), [Expr::DottedNameExpr(argument)] if ast.get(*argument).parts.len() == 2)
        && ast.get(callee).name == "unnest"
}

/// A row input an Unnest argument may read:
/// `FromClause | TableFunctionFromClause | JoinClause`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnnestInput {
    /// The body's FROM input.
    FromClause(Id<FromClause>),
    /// The body's table-function FROM input.
    TableFunctionFromClause(Id<TableFunctionFromClause>),
    /// A named JOIN.
    JoinClause(Id<JoinClause>),
}

/// `unnest_source_inputs` (D-S05-2): the row bindings
/// `let o = unnest(binding.field)` may read, each with its written input, in
/// written order: the FROM input when it is written before the let, and every
/// CROSS, INNER or LEFT named JOIN written before it. A RIGHT or FULL JOIN
/// target is not one, nor a SEMI or ANTI target, which only a lowered
/// `any(...)` writes. This is the one visibility rule of an Unnest argument:
/// normalization and the Unnest facts both read it.
#[must_use]
pub fn unnest_source_inputs(
    ast: &Ast,
    body: Body,
    let_id: Id<QueryLetDeclaration>,
) -> Vec<(String, UnnestInput)> {
    let declaration = ast.get(let_id);
    let position = (declaration.span.line, declaration.span.column);
    let mut found = Vec::new();
    match body.input(ast) {
        SelectFrom::TableFunctionFromClause(id) => {
            let clause = ast.get(id);
            if (clause.span.line, clause.span.column) < position {
                found.push((
                    clause.binding_name.clone(),
                    UnnestInput::TableFunctionFromClause(id),
                ));
            }
        }
        SelectFrom::FromClause(id) => {
            let clause = ast.get(id);
            if (clause.span.line, clause.span.column) < position {
                // `binding_name or source_name`: an empty binding name falls through.
                let name = clause
                    .binding_name
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&clause.source_name);
                found.push((name.to_owned(), UnnestInput::FromClause(id)));
            }
        }
    }
    found.extend(body.join_clauses(ast).iter().filter_map(|&id| {
        let join = ast.get(id);
        (join.uses_named_input
            && UNNEST_JOIN_KINDS.contains(&join.kind)
            && (join.span.line, join.span.column) < position)
            .then(|| {
                (
                    join.target_binding_name.clone(),
                    UnnestInput::JoinClause(id),
                )
            })
    }));
    found
}

/// `admitted_header`: an entry query whose own body reads a relation with
/// `from`; its relation lets may read the header too (Phase70 S11), unless
/// one of them reads a table function: like a table-function body of its
/// own, such a query keeps its header unadmitted.
#[must_use]
pub fn admitted_header(ast: &Ast, definition: NodeId) -> bool {
    if ast.cast::<QueryDef>(definition).is_some() {
        return true;
    }
    let Some(block) = ast.cast::<BlockRelationDef>(definition) else {
        return false;
    };
    let block = ast.get(block);
    let reads_from = |body: RelationBody| match body {
        RelationBody::SelectBody(select) => Some(ast.get(select).from_clause),
        _ => None,
    };
    block.kind == ModuleDeclarationKind::Query
        && matches!(reads_from(block.body), Some(SelectFrom::FromClause(_)))
        && !block.let_relations.iter().any(|id| {
            matches!(
                reads_from(ast.get(*id).body),
                Some(SelectFrom::TableFunctionFromClause(_))
            )
        })
}

/// The port of crate-dag 4.2: the two `semantic` reads of
/// `unadmitted_syntax_diagnostics`, which its callers (`semantic.analyzer`,
/// `_project.check`) provide.
pub trait SemanticHooks {
    /// Whether `semantic.inline_functions._tree_nodes(script)` holds a call
    /// `now(...)` whose callee is a `NameExpr`.
    fn now_called(&self, ast: &Ast, script: Id<Script>) -> bool;

    /// `semantic.generators.generator_diagnostics(script, single_file=...,
    /// explicit_modules=...)`.
    fn generator_diagnostics(
        &self,
        ast: &Ast,
        script: Id<Script>,
        single_file: bool,
        explicit_modules: bool,
    ) -> Vec<Arc<Diagnostic>>;
}

macro_rules! to_explicit_modules {
    () => {
        "Put this file in a project whose pietto.toml sets `schema_version = 2` and check it with \
         `pietto check --project`"
    };
}

macro_rules! nested_unadmitted {
    ($subject:literal, $flat:literal, $call:literal) => {
        (
            "PIE-S2801",
            concat!(
                $subject,
                " available only in ",
                explicit_modules!(),
                ". ",
                to_explicit_modules!(),
                $flat,
                $call
            ),
            concat!(to_explicit_modules!(), $flat, $call),
        )
    };
    ($subject:literal, $call:literal) => {
        [
            nested_unadmitted!($subject, "", $call),
            nested_unadmitted!($subject, ", or join the rows and read them flat", $call),
        ]
    };
}

macro_rules! constant_parameter_hint {
    () => {
        "In a single file, write the value as a top-level constant, such as \
         `cutoff: Date = \"2024-01-31\"`, and change it with `--set cutoff=2024-02-29`."
    };
}

/// `_COLLECT_UNADMITTED` (D71.01): `(code, message, suggestion)` in a `schema_version = 1`
/// project, which has no JOIN to read the rows flat with, and in a single file.
const COLLECT_UNADMITTED: [(&str, &str, &str); 2] = nested_unadmitted!(
    "Collect relation reads are",
    "; `collect(relation)` is still an ordinary function call."
);

/// `_UNNEST_UNADMITTED` (D71.02), as [`COLLECT_UNADMITTED`].
const UNNEST_UNADMITTED: [(&str, &str, &str); 2] = nested_unadmitted!(
    "Unnest is",
    "; a module that defines its own `unnest` keeps an ordinary function call."
);

/// `_SINGLE_FILE_PARAMETER` (Phase73 C8): `_UNADMITTED[QueryParameter]` with
/// the single-file hint.
const SINGLE_FILE_PARAMETER: (&str, &str, &str) = (
    "PIE-S2346",
    concat!(
        "Query header parameters are available only in ",
        explicit_modules!(),
        ", on a query that reads a relation with FROM and has no relation let reading a table \
         function. ",
        constant_parameter_hint!()
    ),
    constant_parameter_hint!(),
);

/// The refusal of `by` in a call that takes no keys.
pub const BY_OUTSIDE_TOTAL: &str = "`by` in a call names the group keys of `total(measure, by key)`; \
                                no other call takes it";

/// The refusal of a model in a `schema_version = 1` project, and its hint.
const FLAT_MODEL: &str = "A `schema_version = 1` project has no models.";
const FLAT_MODEL_HINT: &str =
    "Set `schema_version = 2` in pietto.toml; its modules declare, export and import models.";

/// The refusal of a constant in a `schema_version = 1` project, and its hint.
const FLAT_CONSTANT: &str = "A `schema_version = 1` project has no top-level constants.";
const FLAT_CONSTANT_HINT: &str =
    "Set `schema_version = 2` in pietto.toml; its modules declare, export and import constants.";

/// The refusal of a flag of subtotals in a `schema_version = 1` project.
const FLAT_FLAG: &str = concat!(
    "The flags of subtotals (`grouping` and `grouping_id`) are available only in single files and ",
    explicit_modules!(),
    "."
);

/// `_NOW_ALLOWED`: the positions a `now()` call stands in.
const NOW_ALLOWED: [&str; 3] = ["select_items", "where_clause", "join_filters"];

/// `_NOW_ONLY`.
const NOW_ONLY: &str = "`now()` is available only in a SELECT item or a WHERE comparison";

/// `_NOW_REFUSED`: the positions that say what to write instead.
const NOW_REFUSED: [(&str, &str); 4] = [
    (
        "group_key",
        "`now()` cannot be in a GROUP BY key: every row has the same `now()`, so it never splits a \
         group",
    ),
    (
        "order_by_clause",
        "`now()` cannot be in an ORDER BY key: every row has the same `now()`; order by a field",
    ),
    (
        "join_clauses",
        "`now()` cannot be in a JOIN condition; compare it in WHERE",
    ),
    (
        "derive_expression",
        "`now()` cannot be in a field derive, which reads one stored row; select `now()` in a query",
    ),
];

/// Before type checking, the visible inputs must declare exactly one field of this name.
fn text_field(
    ast: &Ast,
    script: Id<Script>,
    body: Body,
    read: &RelationMembershipExpr,
) -> Option<String> {
    let SelectFrom::FromClause(from) = body.input(ast) else {
        return None;
    };
    let name = &read.relation_name;
    if body
        .naming_declarations(ast)
        .iter()
        .any(|&id| ast.get(id).name == *name)
    {
        return None;
    }
    let declared = |name: &str| {
        let mut matches = ast
            .get(script)
            .definitions
            .iter()
            .filter(|item| ast.node(item.raw()).text_field("name") == Some(name));
        let &item = matches.next()?;
        matches.next().is_none().then_some(item)
    };
    let joins = body
        .join_clauses(ast)
        .iter()
        .map(|&id| ast.get(id))
        .filter(|join| (join.span.line, join.span.column) < (read.span.line, read.span.column))
        .map(|join| join.uses_named_input.then_some(&join.target_relation_name));
    let mut found = false;
    for input in std::iter::once(Some(&ast.get(from).source_name)).chain(joins) {
        let Definition::SourceDef(source) = declared(input?)? else {
            return None;
        };
        let Definition::ShapeDef(shape) = declared(ast.get(source).shape_name.as_deref()?)? else {
            return None;
        };
        for id in ast.get(shape).fields() {
            let field = ast.get(id);
            if field.name == *name {
                if found || ast.get(field.type_expr).name != "Text" {
                    return None;
                }
                found = true;
            }
        }
    }
    found.then(|| name.clone())
}

/// The way for `"a" in t` and `"a" not in t`, a part of a text for Python: `in t` reads the relation
/// `t` here.
#[must_use]
pub fn text_membership_way(
    ast: &Ast,
    script: Id<Script>,
    body: Option<Body>,
    raw: NodeId,
) -> Option<String> {
    let read = ast.get(ast.cast::<RelationMembershipExpr>(raw)?);
    let Expr::LiteralExpr(literal) = read.value else {
        return None;
    };
    let LiteralValue::Str(text) = &ast.get(literal).value else {
        return None;
    };
    let field = body.and_then(|body| text_field(ast, script, body, read));
    let operands = [text_literal(text), field];
    let word = if read.negated {
        "not in text"
    } else {
        "in text"
    };
    let mut text = way(Kind::Operator, word, "", &operands)?.text;
    if operands[1].is_none() {
        text.push_str("; `contains` needs a Text value");
    }
    Some(text)
}

/// `_diagnostic`: an error at `span`.
fn diagnostic(code: &str, message: &str, span: &Span, suggestion: Option<&str>) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        Arc::new(SourceLocation::new(
            span.path.as_deref().cloned(),
            span.line.into(),
            span.column.into(),
            Some(span.end_line.into()),
            Some(span.end_column.into()),
        )),
        suggestion.map(pyvalue::PyStr::from),
    ))
}

/// `source_order`: the `(path, line, column, code, end)` order of
/// pre-admission diagnostics.
#[must_use]
pub fn source_order(item: &Diagnostic) -> (pyvalue::PyStr, i64, i64, &str, i64, i64) {
    let location = &item.location;
    (
        location.path.clone().unwrap_or_default(),
        location.line,
        location.column,
        &item.code,
        location.end_line.unwrap_or(0),
        location.end_column.unwrap_or(0),
    )
}

/// `sorted(found, key=source_order)`: stable, so equal keys keep their order.
fn sort_in_source_order(found: &mut [Arc<Diagnostic>]) {
    found.sort_by(|left, right| source_order(left).cmp(&source_order(right)));
}

/// The next node a dataclass walk pops: a tuple pushes its items in order
/// (so the stack pops its last item first), a leaf is skipped.
fn pop_node<C: Clone>(pending: &mut Vec<(FieldValue, C)>) -> Option<(NodeId, C)> {
    while let Some((value, context)) = pending.pop() {
        match value {
            FieldValue::Node(raw) => return Some((raw, context)),
            FieldValue::Tuple(items) => {
                pending.extend(items.into_iter().map(|item| (item, context.clone())));
            }
            FieldValue::Leaf => {}
        }
    }
    None
}

/// `type(callee) is NameExpr and callee.name == name`.
fn callee_is(ast: &Ast, callee: NameOrDotted, names: &[&str]) -> bool {
    matches!(callee, NameOrDotted::NameExpr(id) if names.contains(&ast.get(id).name.as_str()))
}

/// `nested_relation_syntax_diagnostics`: PIE-S2801 at every Collect read and
/// Unnest let, in source order: their spellings outside an
/// `EXPLICIT_MODULES` project (D71.01, D71.05).
#[must_use]
pub fn nested_relation_syntax_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    single_file: bool,
) -> Vec<Arc<Diagnostic>> {
    let user_functions: BTreeSet<String> = ast
        .get(script)
        .definitions
        .iter()
        .filter_map(|definition| match definition {
            Definition::FunctionDef(id) => Some(ast.get(*id).name.clone()),
            _ => None,
        })
        .collect();
    let mut found = Vec::new();
    let mut pending = vec![(FieldValue::Node(script.raw()), ())];
    while let Some((raw, ())) = pop_node(&mut pending) {
        if let Some(id) = ast.cast::<CollectRelationExpr>(raw) {
            let (code, message, suggestion) = COLLECT_UNADMITTED[usize::from(single_file)];
            found.push(diagnostic(
                code,
                message,
                &ast.get(id).span,
                Some(suggestion),
            ));
        } else if let Some(body) = Body::of(ast, raw) {
            let (code, message, suggestion) = UNNEST_UNADMITTED[usize::from(single_file)];
            found.extend(
                unnest_lets(ast, body, &user_functions)
                    .into_iter()
                    .map(|(let_id, _)| {
                        diagnostic(code, message, &ast.get(let_id).span, Some(suggestion))
                    }),
            );
        }
        pending.extend(ast.fields(raw).into_iter().map(|(_, value)| (value, ())));
    }
    sort_in_source_order(&mut found);
    found
}

/// `now_position_diagnostics`: PIE-S2387 at every `now()` call outside a
/// SELECT item or a WHERE. A `let` or SELECT item that a GROUP BY or ORDER BY
/// of its body names is that key. A call with arguments is not the builtin.
/// The shared walk of the script tells first whether it calls `now()` at all.
#[must_use]
pub fn now_position_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    hooks: &dyn SemanticHooks,
) -> Vec<Arc<Diagnostic>> {
    if !hooks.now_called(ast, script) {
        return Vec::new();
    }
    type Keys = Rc<HashMap<String, &'static str>>;
    let mut found = Vec::new();
    let mut pending: Vec<(FieldValue, (Option<&'static str>, Keys))> =
        vec![(FieldValue::Node(script.raw()), (None, Rc::default()))];
    while let Some((raw, (mut position, mut keys))) = pop_node(&mut pending) {
        if let Some(call) = ast.cast::<CallExpr>(raw) {
            let call = ast.get(call);
            if callee_is(ast, call.callee, &["now"])
                && call.arguments.is_empty()
                && !position.is_some_and(|position| NOW_ALLOWED.contains(&position))
            {
                let message = NOW_REFUSED
                    .iter()
                    .find(|(refused, _)| Some(*refused) == position)
                    .map_or(NOW_ONLY, |(_, message)| message);
                found.push(diagnostic("PIE-S2387", message, &call.span, None));
            }
        }
        let body = Body::of(ast, raw);
        if let Some(body) = body {
            keys = Rc::new(body.key_positions(ast));
        } else if let Some(id) = ast.cast::<LetBinding>(raw) {
            position = Some(keys.get(&ast.get(id).name).copied().unwrap_or("let"));
        } else if let Some(id) = ast.cast::<QueryLetDeclaration>(raw) {
            position = Some(keys.get(&ast.get(id).name).copied().unwrap_or("let"));
        } else if let Some(id) = ast.cast::<SelectItem>(raw) {
            let alias = ast.get(id).alias.as_deref().unwrap_or("");
            position = keys.get(alias).copied().or(position);
        } else if ast.cast::<WindowExpr>(raw).is_some() {
            position = Some("window");
        }
        let derive = ast.kind(raw) == NodeKind::FieldDef;
        for (name, value) in ast.fields(raw) {
            let named = body.is_some() || derive && name == "derive_expression";
            pending.push((
                value,
                (if named { Some(name) } else { position }, keys.clone()),
            ));
        }
    }
    found
}

/// `unadmitted_syntax_diagnostics`: every parsed occurrence of a form no
/// existing reader may see, in source order.
///
/// Single-file and `LEGACY_FLAT` callers keep every family gated, except
/// that a single-file caller admits inline `def` functions; an
/// `EXPLICIT_MODULES` caller admits the families its readers implement, up to
/// [`MAX_RELATION_LETS`] relation lets per table or query, and the header of
/// an entry query whose own body reads a relation with `from`, with or
/// without relation lets (none reading a table function), whose parameter
/// types are still read; headers of any other body stay unadmitted. An
/// EXISTS, scalar or IN read is admitted only inside a relation body.
#[must_use]
pub fn unadmitted_syntax_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    explicit_modules: bool,
    single_file: bool,
    hooks: &dyn SemanticHooks,
) -> Vec<Arc<Diagnostic>> {
    let mut found = if explicit_modules {
        Vec::new()
    } else {
        nested_relation_syntax_diagnostics(ast, script, single_file)
    };
    found.extend(now_position_diagnostics(ast, script, hooks));
    let mut pending = vec![(FieldValue::Node(script.raw()), None::<Body>)];
    while let Some((raw, body)) = pop_node(&mut pending) {
        let kind = ast.kind(raw);
        if let (Some(&(_, code, message)), Some(span)) = (
            UNADMITTED.iter().find(|(family, ..)| *family == kind),
            ast.node(raw).span(),
        ) {
            let admitted = explicit_modules
                && explicit_modules_admits(kind)
                && (body.is_some() || !BODY_ONLY.contains(&kind))
                || single_file && matches!(kind, NodeKind::FunctionDef | NodeKind::GroupingSets);
            // A recursive let lowers to auxiliary lets and/or VALUES. Only the
            // outer let was written. Report its own admission error once.
            let generated = span.occurrence != 0
                && matches!(kind, NodeKind::LetRelationDef | NodeKind::ValuesBody);
            if !admitted && !generated {
                if single_file && kind == NodeKind::QueryParameter {
                    let (code, message, hint) = SINGLE_FILE_PARAMETER;
                    found.push(diagnostic(code, message, span, Some(hint)));
                } else {
                    let way = text_membership_way(ast, script, body, raw);
                    let message = way.as_ref().map_or_else(
                        || message.to_owned(),
                        |way| format!("{message} {}", sentence(way)),
                    );
                    let way = way.as_deref().and_then(suggestion);
                    found.push(diagnostic(code, &message, span, way));
                }
            }
        }
        if let Some(id) = (ast.cast::<ModelDef>(raw)).filter(|_| !single_file && !explicit_modules)
        {
            let name = &ast.get(id).name_span;
            let message = format!("{FLAT_MODEL} {FLAT_MODEL_HINT}");
            found.push(diagnostic(
                "PIE-S2901",
                &message,
                name,
                Some(FLAT_MODEL_HINT),
            ));
        }
        if let Some(id) =
            (ast.cast::<ConstantDef>(raw)).filter(|_| !single_file && !explicit_modules)
        {
            found.push(diagnostic(
                "PIE-S2392",
                &format!("{FLAT_CONSTANT} {FLAT_CONSTANT_HINT}"),
                &ast.get(id).span,
                Some(FLAT_CONSTANT_HINT),
            ));
        }
        if let Some(id) = ast.cast::<JoinClause>(raw) {
            let join = ast.get(id);
            if !join.uses_named_input
                || join.source_binding_name.is_some()
                || !join.traversal_steps.is_empty()
            {
                let (code, message) = LEGACY_JOIN;
                found.push(diagnostic(code, message, &join.span, None));
            }
        } else if let Some(id) = ast.cast::<RelationshipMetadata>(raw) {
            let (code, message) = LEGACY_RELATIONSHIP;
            found.push(diagnostic(code, message, &ast.get(id).span, None));
        } else if let Some(id) = ast.cast::<CallExpr>(raw) {
            let call = ast.get(id);
            if !single_file
                && !explicit_modules
                && callee_is(ast, call.callee, &["grouping", "grouping_id"])
            {
                found.push(diagnostic("PIE-S2319", FLAT_FLAG, &call.span, None));
            }
            if let Some(by) = call.by
                && !callee_is(ast, call.callee, &["total"])
            {
                found.push(diagnostic(
                    "PIE-S2908",
                    BY_OUTSIDE_TOTAL,
                    &ast.get(by).span,
                    None,
                ));
            }
            if !call.aggregate_order_by.is_empty()
                && !callee_is(ast, call.callee, &["string_agg", "first", "last"])
            {
                found.push(diagnostic(
                    "PIE-S2104",
                    "Internal ORDER BY is only supported by string_agg, first and last",
                    &call.span,
                    None,
                ));
            }
        } else if let Some(id) = ast.cast::<WindowExpr>(raw) {
            let call = ast.get(ast.get(id).call);
            if !call.aggregate_order_by.is_empty() {
                let hint = callee_is(ast, call.callee, &["first", "last"])
                    .then_some("for one value per group, drop the `window(...)`");
                let message = hint.map_or_else(
                    || "Internal ORDER BY is not supported in a window".to_owned(),
                    |hint| format!("Internal ORDER BY is not supported in a window; {hint}"),
                );
                found.push(diagnostic("PIE-S2104", &message, &call.span, hint));
            }
        } else if let Some(id) = ast.cast::<TableFunctionFromClause>(raw) {
            let call = ast.get(ast.get(id).call);
            if !call.aggregate_order_by.is_empty() {
                found.push(diagnostic(
                    "PIE-S2104",
                    "Internal ORDER BY is not supported in a table-function input",
                    &call.span,
                    None,
                ));
            }
        }
        if let Some(id) = ast
            .cast::<BlockRelationDef>(raw)
            .filter(|_| explicit_modules)
        {
            found.extend(excess_relation_lets(ast, ast.get(id)));
        }
        let body = match kind {
            NodeKind::TypeExpr => None,
            _ if Body::admits(kind) => Body::of(ast, raw),
            _ => body,
        };
        let header = if explicit_modules && admitted_header(ast, raw) {
            header_parameters(ast, raw)
        } else {
            None
        };
        for (name, value) in ast.fields(raw) {
            let value = match header {
                // The header is admitted; a form inside a parameter type is not.
                Some(parameters) if name == "parameters" => FieldValue::Tuple(
                    parameters
                        .iter()
                        .map(|&parameter| FieldValue::Node(ast.get(parameter).r#type.raw()))
                        .collect(),
                ),
                _ => value,
            };
            pending.push((value, body));
        }
    }
    found.extend(hooks.generator_diagnostics(ast, script, single_file, explicit_modules));
    sort_in_source_order(&mut found);
    found
}

/// The `parameters` of a `QueryDef` or `BlockRelationDef`, the two
/// definitions `admitted_header` may admit.
fn header_parameters(ast: &Ast, raw: NodeId) -> Option<&[Id<QueryParameter>]> {
    if let Some(id) = ast.cast::<QueryDef>(raw) {
        return Some(&ast.get(id).parameters);
    }
    ast.cast::<BlockRelationDef>(raw)
        .map(|id| ast.get(id).parameters.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::decode_document;

    fn fixture(name: &str) -> (Ast, NodeId) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        let (ast, root) =
            decode_document(&std::fs::read_to_string(path).expect("read")).expect("decode");
        (ast, root.expect("root"))
    }

    #[test]
    fn tables_match_python() {
        assert_eq!(
            UNADMITTED[1].2,
            "Query header parameters are available only in EXPLICIT_MODULES projects (schema version 2), on a \
             query that reads a relation with FROM and has no relation let reading a table function."
        );
        assert_eq!(
            UNADMITTED[3].2,
            "Scalar relation reads are available only inside a FROM-based relation body in EXPLICIT_MODULES \
             projects (schema version 2)."
        );
        assert!(explicit_modules_admits(NodeKind::FunctionDef));
        assert!(!explicit_modules_admits(NodeKind::QueryParameter));
    }

    #[test]
    fn unnest_reads_from_a_handmade_let() {
        // handmade-unnest-relation: `let o = unnest(u.tags)` with no body around it.
        let (ast, root) = fixture("handmade-unnest-relation.ast.json");
        let relation = ast.get(
            ast.cast::<crate::ast_nodes::UnnestRelationDef>(root)
                .expect("unnest view"),
        );
        assert!(is_unnest_call(&ast, ast.get(relation.source).expression));
    }
}
