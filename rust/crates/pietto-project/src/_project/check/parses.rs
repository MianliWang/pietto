//! File-local syntax and the conditions for reusing one SQL analysis.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, Id, ModuleDeclarationKind, ModuleStatement, Script,
};
use pietto_diag::errors::StrOrPath;
use pietto_project_core::_project::module_graph::module_import_closure;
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
    pub named: Option<&'a mut NamedSelection>,
}

/// These ordered source replacements are local to a single call. They never
/// change the identities, sources or scope of the retained analysis.
pub struct NamedSelection {
    module: PyStr,
    changes: Vec<(usize, ProjectSource, ProjectSource)>,
}

impl NamedSelection {
    pub fn new(module: &PyStr) -> Self {
        Self {
            module: module.clone(),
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
        let closure = module_import_closure(self.arena, &previous.modules, &named.module);
        if closure.is_empty() {
            return false;
        }
        let selected: HashSet<_> = closure.iter().map(|m| &m.path).collect();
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
            if selected.contains(&parsed.path)
                || parsed.path != input.entry.identity.path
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
            if old_text != new_text {
                let Some(old_body) = private_projection(self.arena, parsed.written) else {
                    return false;
                };
                if private_projection(ast, input.ast) != Some(old_body) {
                    return false;
                }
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

type RelationImport<'a> = (ModuleDeclarationKind, &'a str, Option<&'a str>);

/// Compare the authored inputs in order, never node IDs from different arenas.
/// Only locations and unique output names can vary. No reader can observe
/// those names: one unexported query, no sibling, no downstream clause.
#[derive(PartialEq, Eq)]
struct PrivateProjection<'a> {
    imports: Vec<(&'a str, Vec<RelationImport<'a>>)>,
    owner: &'a str,
    source: &'a str,
    binding: Option<&'a str>,
    reads: Vec<&'a [String]>,
}

fn private_projection(ast: &Ast, script: Id<Script>) -> Option<PrivateProjection<'_>> {
    let script = ast.get(script);
    let [Definition::QueryDef(id)] = script.definitions.as_slice() else {
        return None;
    };
    let query = ast.get(*id);
    if !script.constants.is_empty()
        || !script.models.is_empty()
        || !script.relationships.is_empty()
        || !script.relationship_templates.is_empty()
        || query.order_by_clause.is_some()
        || query.satisfying_clause.is_some()
        || query.qualify_clause.is_some()
        || query.where_clause.is_some()
        || query.group_by_clause.is_some()
        || query.let_clause.is_some()
        || query.distinct_clause.is_some()
        || query.limit_clause.is_some()
        || !query.named_windows.is_empty()
        || !query.naming_declarations.is_empty()
        || !query.join_clauses.is_empty()
        || !query.join_filters.is_empty()
        || !query.parameters.is_empty()
    {
        return None;
    }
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
    let mut names = HashSet::new();
    let mut reads = Vec::new();
    for &item in &query.select_items {
        let name = _projection_output_name(ast, item)?;
        if name.starts_with('_') || !names.insert(name) {
            return None;
        }
        reads.push(match ast.get(item).expression {
            Expr::NameExpr(id) => std::slice::from_ref(&ast.get(id).name),
            Expr::DottedNameExpr(id) => ast.get(id).parts.as_slice(),
            _ => return None,
        });
    }
    let from = ast.get(query.from_clause);
    Some(PrivateProjection {
        imports,
        owner: &query.name,
        source: &from.source_name,
        binding: from.binding_name.as_deref(),
        reads,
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
