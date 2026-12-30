//! File-local syntax and the conditions for reusing one SQL analysis.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, LiteralValue, ModuleDeclarationKind, ModuleStatement, Script, Span,
};
use pietto_diag::errors::StrOrPath;
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaStatus, ProjectResolvedTypeKind, ProjectRowField, ProjectRowSchema,
    ProjectSymbolKind,
};
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_semantic::semantic::constants::_int64;
use pietto_semantic::semantic::relation_schemas::_projection_output_name;
use pietto_syntax::parser_api::{ParseResult, parse_project_source};
use pyvalue::PyStr;

use super::{
    _Read, _has_errors, ProjectDiscoveryResult, ProjectPackageCompilation, ProjectParseCheckResult,
    ProjectPinnedRoot, ProjectSelectedInputEntry, ProjectSelectedInputIndex, ProjectSource,
    S_IFREG,
};

/// One named JSON emission can project the original analysis onto a fresh
/// read. Other consumers, notably a batch or execution, need the entire root.
pub struct SQLPrior<'a> {
    pub arena: &'a Ast,
    pub parsed: &'a Arc<ProjectParseCheckResult>,
    pub completed: &'a ProjectConcreteCompletedSemanticResult,
    pub named: Option<&'a mut NamedSelection>,
}

/// These ordered source replacements are local to a single call. They never
/// change the identities, sources or scope of the retained analysis.
pub struct NamedSelection {
    module: PyStr,
    kind: String,
    name: PyStr,
    changes: Vec<(usize, ProjectSource, ProjectSource)>,
}

impl NamedSelection {
    pub fn new(module: &PyStr, kind: &str, name: &PyStr) -> Self {
        Self {
            module: module.clone(),
            kind: kind.to_owned(),
            name: name.clone(),
            changes: Vec::new(),
        }
    }

    pub fn changes(&self) -> &[(usize, ProjectSource, ProjectSource)] {
        &self.changes
    }
}

impl SQLPrior<'_> {
    pub(super) fn permits(
        &mut self,
        ast: &Ast,
        selection: &ProjectDiscoveryResult,
        package: &Option<Arc<ProjectPackageCompilation>>,
        read: &[_Read],
    ) -> bool {
        let previous = self.parsed;
        if previous.compilation_mode != selection.compilation_mode
            || previous.root != selection.root
            || previous.pinned_root != selection.pinned_root
            || previous.config_path != selection.config_path
            || &previous.package_compilation != package
            || previous.trusted_source_snapshots.len() != read.len()
        {
            return false;
        }
        if same_inputs(previous, selection, package, read) {
            return true;
        }
        let Some(named) = self.named.as_mut() else {
            return false;
        };
        if package.is_some()
            || previous.parsed_inputs.len() != read.len()
            || selection
                .selected_input_index
                .as_ref()
                .is_none_or(|i| i.entries.len() != read.len())
        {
            return false;
        }
        let Some(declarations) = independent_declarations(self.arena, self.completed, named) else {
            return false;
        };
        let mut changes = Vec::new();
        for (position, (input, old)) in read
            .iter()
            .zip(&previous.trusted_source_snapshots)
            .enumerate()
        {
            let _Read::Input(input) = input else {
                return false;
            };
            if *old == input.trusted_source {
                continue;
            }
            use ProjectSource::ProjectTrustedSourceSnapshot as File;
            let (File(before), File(now)) = (old, &input.trusted_source) else {
                return false;
            };
            let parsed = &previous.parsed_inputs[position];
            if parsed.path != input.entry.identity.path
                || !same_file(&before.selected_input, &input.entry)
                || before.constants != now.constants
                || !input.diagnostics.is_empty()
                || !input.gate.is_empty()
                || !input.existence_diagnostics.is_empty()
                // Each source receipt must spend exactly its original byte budget.
                || before.byte_count.checked_ilog10() != now.byte_count.checked_ilog10()
            {
                return false;
            }
            if before.source_text == now.source_text {
                continue;
            }
            let old_text = before.source_text.trim_end_matches(['\r', '\n']);
            let new_text = now.source_text.trim_end_matches(['\r', '\n']);
            if old_text != new_text
                && !independent_edits(
                    &declarations,
                    &parsed.path,
                    (self.arena, self.arena.get(parsed.written), old_text),
                    (ast, ast.get(input.ast), new_text),
                )
            {
                return false;
            }
            changes.push((position, old.clone(), input.trusted_source.clone()));
        }
        named.changes = changes;
        true
    }
}

/// The opened regular file may have new content and times. No change of
/// selection, physical identity, target or symlink is a content-only edit.
fn same_file(old: &ProjectSelectedInputEntry, new: &ProjectSelectedInputEntry) -> bool {
    !old.final_leaf_is_symlink
        && !new.final_leaf_is_symlink
        && old.identity == new.identity
        && old.position == new.position
        && old.project_input == new.project_input
        && old.canonical_path == new.canonical_path
        && old.final_target_state == old.logical_leaf_state
        && new.final_target_state == new.logical_leaf_state
        && old.final_target_state.file_type == S_IFREG
        && new.final_target_state.file_type == S_IFREG
        && old.final_target_state.physical_identity == new.final_target_state.physical_identity
}

struct EditProof {
    source: Option<Arc<ProjectRowSchema>>,
    has_readers: bool,
}

type Declarations<'a> = HashMap<(&'a PyStr, ProjectSymbolKind, &'a str), EditProof>;

/// Walk the completion schedule from consumers to inputs. Admit an input
/// only after every reader is known to be a private, unselected direct
/// projection in the same module. One other use anywhere in a chain stops
/// reuse all the way back to its producer.
fn independent_declarations<'a>(
    ast: &Ast,
    completed: &'a ProjectConcreteCompletedSemanticResult,
    selected: &NamedSelection,
) -> Option<Declarations<'a>> {
    let facts = completed.semantic_result.module_semantic_facts.as_ref()?;
    let topology = &completed.completion.topology;
    let excluded: HashSet<_> = completed
        .semantic_result
        .module_exports
        .as_ref()?
        .surfaces
        .iter()
        .flat_map(|s| &s.entries)
        .map(|export| &export.target_identity)
        .chain(
            topology
                .expression_uses
                .iter()
                .map(|edge| &edge.target.identity),
        )
        .collect();
    let mut readers = HashMap::<_, Vec<_>>::new();
    for edge in &topology.dependencies {
        readers
            .entry(&edge.target)
            .or_default()
            .push(&edge.consumer);
    }
    let mut private = HashSet::new();
    let mut declarations = HashMap::new();
    let name = selected.name.as_str()?;
    let mut found = false;
    for owner in topology.schedule.iter().rev() {
        let id = &owner.identity;
        if owner.block_local()
            || !matches!(
                id.declaration_kind,
                ProjectSymbolKind::Table | ProjectSymbolKind::Query
            )
        {
            continue;
        }
        if id.module_path == selected.module && id.declared_name == name {
            if found || id.declaration_kind.value() != selected.kind {
                return None;
            }
            found = true;
            continue;
        }
        let uses = readers.get(owner);
        if excluded.contains(id)
            || uses.is_some_and(|all| all.iter().any(|user| !private.contains(*user)))
        {
            continue;
        }
        let matches = facts.find_owner(owner);
        let [relation] = matches.as_slice() else {
            return None;
        };
        let Some(input) = &relation.resolution else {
            continue;
        };
        let target = &input.target_symbol.target_identity;
        // The input state is the exact upstream row retained by semantic
        // analysis. Only a source licenses substituting one of its fields.
        let source = if target.declaration_kind == ProjectSymbolKind::Source {
            relation
                .input_state
                .as_ref()
                .filter(|state| state.status == ProjectRelationRowSchemaStatus::Concrete)
                .and_then(|state| state.schema.clone())
                .filter(|schema| !schema.is_unknown)
        } else {
            if target.module_path == id.module_path
                && let OccDef::Definition(definition) = &owner.definition
                && projection(ast, *definition).is_some_and(|p| p.filter.is_none())
            {
                private.insert(owner);
            }
            None
        };
        let key = (
            &id.module_path,
            id.declaration_kind,
            id.declared_name.as_str(),
        );
        let proof = EditProof {
            source,
            has_readers: uses.is_some(),
        };
        if declarations.insert(key, proof).is_some() {
            return None;
        }
    }
    found.then_some(declarations)
}

type ModuleText<'a> = (&'a Ast, &'a Script, &'a str);

/// Compare the parts of the module outside the independent declarations
/// at the same lines. Changing a label before the selected query must not
/// move that query or one of its input spans.
fn independent_edits(
    declarations: &Declarations<'_>,
    path: &PyStr,
    (before, old, old_text): ModuleText<'_>,
    (now, new, new_text): ModuleText<'_>,
) -> bool {
    // Hidden check and model queries have their own analysis. Do not infer
    // their complete read sets from the ordinary project topology.
    if old.definitions.len() != new.definitions.len()
        || [old, new].into_iter().any(|script| {
            !script.constants.is_empty()
                || !script.models.is_empty()
                || !script.relationships.is_empty()
                || !script.relationship_templates.is_empty()
                || script
                    .definitions
                    .iter()
                    .any(|def| matches!(def, Definition::CheckRuleDef(_)))
        })
    {
        return false;
    }
    for statement in &old.module_statements {
        if let ModuleStatement::ImportStatement(id) = statement
            && before.get(*id).items.iter().any(|&item| {
                matches!(
                    before.get(item).declaration_kind,
                    ModuleDeclarationKind::Constant | ModuleDeclarationKind::Model
                )
            })
        {
            return false;
        }
    }
    // A lone CR is a line break in the parser, but not in str::lines.
    if [old_text, new_text]
        .iter()
        .any(|text| text.lines().any(|line| line.contains('\r')))
    {
        return false;
    }
    let mut left = old_text.split_inclusive('\n');
    let mut right = new_text.split_inclusive('\n');
    let mut next = 1;
    for (&lhs, &rhs) in old.definitions.iter().zip(&new.definitions) {
        let Some(first) = projection(before, lhs) else {
            continue;
        };
        let Some(proof) = declarations.get(&(path, first.kind, first.owner)) else {
            continue;
        };
        let Some(second) = projection(now, rhs) else {
            continue;
        };
        if !first.permits(&second, proof) {
            continue;
        }
        // A module containing only this leaf and unchanged relation imports
        // has no other spans to preserve, even if a leading line was added.
        if old.definitions.len() == 1
            && let Some(imports) = relation_imports(before, old)
        {
            return relation_imports(now, new) == Some(imports);
        }
        let (a, b) = (first.span, second.span);
        let start = a.line.min(b.line);
        if start < next || [a, b].iter().any(|s| s.column != 1 || s.end_line < s.line) {
            return false;
        }
        let keep = (start - next) as usize;
        let skip = |lines: &mut std::str::SplitInclusive<'_, char>, span: &Span| {
            lines
                .by_ref()
                .take((span.line - start) as usize)
                .all(|line| matches!(line, "\n" | "\r\n"))
                && lines.nth((span.end_line - span.line) as usize).is_some()
        };
        if !left.by_ref().take(keep).eq(right.by_ref().take(keep))
            || !skip(&mut left, a)
            || !skip(&mut right, b)
        {
            return false;
        }
        // A trailing private projection can move or change layout without
        // shifting any later declaration or import.
        if a.end_line != b.end_line {
            return left.next().is_none() && right.next().is_none();
        }
        next = a.end_line + 1;
    }
    left.eq(right)
}

type RelationImport<'a> = (ModuleDeclarationKind, &'a str, Option<&'a str>);
type RelationImports<'a> = Vec<(&'a str, Vec<RelationImport<'a>>)>;
fn relation_imports<'a>(ast: &'a Ast, script: &'a Script) -> Option<RelationImports<'a>> {
    let mut imports = Vec::new();
    for statement in &script.module_statements {
        let ModuleStatement::ImportStatement(id) = statement else {
            return None;
        };
        let statement = ast.get(*id);
        let mut items = Vec::new();
        for item in statement.items.iter().map(|id| ast.get(*id)) {
            use ModuleDeclarationKind::{Query, Source, Table};
            if !matches!(item.declaration_kind, Source | Table | Query) {
                return None;
            }
            items.push((
                item.declaration_kind,
                item.exported_name.as_str(),
                item.local_name.as_deref(),
            ));
        }
        imports.push((statement.target.as_str(), items));
    }

    Some(imports)
}

struct Projection<'a> {
    kind: ProjectSymbolKind,
    span: &'a Span,
    owner: &'a str,
    source: &'a str,
    binding: Option<&'a str>,
    filter: Option<(&'a [String], &'a str)>,
    reads: Vec<&'a [String]>,
    labels: IndexSet<String>,
}

impl Projection<'_> {
    fn field<'a>(
        &self,
        schema: Option<&'a ProjectRowSchema>,
        path: &[String],
    ) -> Option<&'a ProjectRowField> {
        let (name, qualifier) = path.split_last()?;
        if qualifier.len() > 1
            || qualifier
                .first()
                .is_some_and(|q| q != self.binding.unwrap_or(self.source))
        {
            return None;
        }
        let field = schema?.fields.get(name)?;
        (field.resolved_type.kind == ProjectResolvedTypeKind::Builtin).then_some(field)
    }

    fn permits(&self, new: &Self, proof: &EditProof) -> bool {
        // A reader requires the entire input signature, including field
        // provenance and output order. Only the predicate value may vary.
        if proof.has_readers && (self.reads != new.reads || !self.labels.iter().eq(&new.labels)) {
            return false;
        }
        let source = proof.source.as_deref();
        self.kind == new.kind
            && self.owner == new.owner
            && self.source == new.source
            && self.binding == new.binding
            && self.filter == new.filter
            && self.filter.is_none_or(|(path, _)| {
                self.field(source, path)
                    .is_some_and(|field| field.resolved_type.name == "Int")
            })
            && self.reads.len() == new.reads.len()
            && self.reads.iter().zip(&new.reads).all(|(a, b)| {
                if a == b {
                    return true;
                }
                // For a changed field require a known source column of the
                // same builtin type and nullability under the same binding.
                let (Some(old), Some(new)) = (self.field(source, a), self.field(source, b)) else {
                    return false;
                };
                a.len() == b.len()
                    && old.resolved_type == new.resolved_type
                    && old.nullability == new.nullability
            })
    }
}

fn field_path(ast: &Ast, expr: Expr) -> Option<&[String]> {
    match expr {
        Expr::NameExpr(id) => Some(std::slice::from_ref(&ast.get(id).name)),
        Expr::DottedNameExpr(id) => Some(&ast.get(id).parts),
        _ => None,
    }
}

/// Only a direct projection, with no clause that can observe an output
/// label. Compare ordered reads, never node IDs from different arenas.
fn projection(ast: &Ast, definition: Definition) -> Option<Projection<'_>> {
    macro_rules! direct {
        ($relation:expr, $kind:expr) => {{
            let query = $relation;
            if query.order_by_clause.is_some()
                || query.satisfying_clause.is_some()
                || query.qualify_clause.is_some()
                || query.group_by_clause.is_some()
                || query.let_clause.is_some()
                || query.distinct_clause.is_some()
                || query.limit_clause.is_some()
                || !query.named_windows.is_empty()
                || !query.naming_declarations.is_empty()
                || !query.join_clauses.is_empty()
                || !query.join_filters.is_empty()
            {
                return None;
            }
            (
                $kind,
                &query.span,
                query.name.as_str(),
                query.from_clause,
                query.where_clause,
                &query.select_items,
            )
        }};
    }
    let (kind, span, owner, from, predicate, items) = match definition {
        Definition::QueryDef(id) if ast.get(id).parameters.is_empty() => {
            direct!(ast.get(id), ProjectSymbolKind::Query)
        }
        Definition::TableDef(id) => direct!(ast.get(id), ProjectSymbolKind::Table),
        _ => return None,
    };
    // A private projection can change the threshold of a direct Int
    // comparison. Keep the operator and binding, and check both literals.
    let filter = if let Some(id) = predicate {
        let Expr::ComparisonExpr(id) = ast.get(id).expression else {
            return None;
        };
        let comparison = ast.get(id);
        let Expr::LiteralExpr(id) = comparison.right else {
            return None;
        };
        let LiteralValue::Int(value) = &ast.get(id).value else {
            return None;
        };
        if !_int64(Some(value)) {
            return None;
        }
        Some((
            field_path(ast, comparison.left)?,
            comparison.operator.as_str(),
        ))
    } else {
        None
    };
    let mut labels = IndexSet::new();
    let mut reads = Vec::new();
    for &item in items {
        let name = _projection_output_name(ast, item)?;
        if name.starts_with('_') || !labels.insert(name) {
            return None;
        }
        reads.push(field_path(ast, ast.get(item).expression)?);
    }

    let from = ast.get(from);
    Some(Projection {
        kind,
        span,
        owner,
        source: &from.source_name,
        binding: from.binding_name.as_deref(),
        filter,
        reads,
        labels,
    })
}

/// Compare ordered, verified inputs, including the exact opened text and the
/// applied constants. IndexMap equality alone ignores package asset order.
fn same_inputs(
    previous: &ProjectParseCheckResult,
    selection: &ProjectDiscoveryResult,
    package: &Option<Arc<ProjectPackageCompilation>>,
    read: &[_Read],
) -> bool {
    if previous.selected_input_index != selection.selected_input_index {
        return false;
    }
    if let (Some(old), Some(new)) = (&previous.package_compilation, package)
        && (!old.module_package.iter().eq(new.module_package.iter())
            || old
                .packages
                .iter()
                .zip(&new.packages)
                .any(|(a, b)| !a.assets.iter().eq(b.assets.iter())))
    {
        return false;
    }
    read.iter()
        .zip(&previous.trusted_source_snapshots)
        .all(|(input, source)| {
            matches!(input, _Read::Input(item)
            if matches!(source, ProjectSource::ProjectTrustedSourceSnapshot(_))
                && item.trusted_source == *source)
        })
}

#[derive(Default)]
pub struct ModuleParses {
    root: Option<ProjectPinnedRoot>,
    modules: HashMap<PyStr, Parsed>,
}

struct Parsed {
    text: String,
    syntax: ParseResult,
    chains: usize,
}

impl ModuleParses {
    pub(super) fn select(&mut self, root: &ProjectPinnedRoot, index: &ProjectSelectedInputIndex) {
        if self.root.as_ref() != Some(root) {
            self.modules.clear();
            self.root = Some(root.clone());
        } else {
            let selected: HashSet<_> = index.entries.iter().map(|e| &e.identity.path).collect();
            self.modules.retain(|path, _| selected.contains(path));
        }
    }

    pub(super) fn parse(&mut self, path: &PyStr, text: &str, left: &mut usize) -> ParseResult {
        // A hit consumes the same project-wide budget. If it no longer fits, the
        // parser must report the exact offending expression in this selection.
        if let Some(old) = self.modules.get(path)
            && old.text == text
            && let Some(remaining) = left.checked_sub(old.chains)
        {
            *left = remaining;
            return old.syntax.clone();
        }
        self.modules.remove(path);
        let before = *left;
        let syntax = parse_project_source(text, Some(StrOrPath::Str(path)), left);
        if syntax.ast.is_some() && !_has_errors(&syntax.diagnostics) {
            self.modules.insert(
                path.clone(),
                Parsed {
                    text: text.to_owned(),
                    syntax: syntax.clone(),
                    chains: before - *left,
                },
            );
        }
        syntax
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_module_still_spends_the_nested_comparison_budget() {
        let mut session = ModuleParses::default();
        let path = PyStr::from("b.pietto");
        let text = "type T = Int ensure 0 < (1 if 0 < value < 9 else 2) < 9\n";
        let mut left = 2;
        let first = session.parse(&path, text, &mut left);
        assert!(first.ast.is_some());
        assert_eq!(left, 1);
        let cached = session.parse(&path, text, &mut left);
        assert_eq!(left, 0);
        assert_eq!(cached.ast, first.ast);
        assert!(std::ptr::eq(
            cached.nodes.get(cached.ast.unwrap()),
            first.nodes.get(first.ast.unwrap()),
        ));
        let failed = session.parse(&path, text, &mut left);
        let fresh = parse_project_source(text, Some(StrOrPath::Str(&path)), &mut 0);
        assert!(_has_errors(&failed.diagnostics));
        assert_eq!(failed.diagnostics, fresh.diagnostics);
        assert!(session.modules.is_empty());
    }
}
