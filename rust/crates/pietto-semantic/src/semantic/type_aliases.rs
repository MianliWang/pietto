//! Mirror of `pietto.semantic.type_aliases` (`src/pietto/semantic/type_aliases.py`, 98 lines; Pietto 191f0eed).
#![allow(clippy::type_complexity)] // Python signatures kept (RS-6)

use std::cell::Cell;
use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition, Id, Script, TypeDef, TypeExpr};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::semantic::model::{ResolvedType, TypeKind};
use crate::semantic::shapes::span_location;

/// py: `_UNKNOWN_EXPANSION = ResolvedType(name="<unknown>", kind=TypeKind.UNKNOWN)`
pub static _UNKNOWN_EXPANSION: LazyLock<Arc<ResolvedType>> = LazyLock::new(|| {
    Arc::new(ResolvedType {
        name: "<unknown>".to_owned(),
        kind: TypeKind::Unknown,
        definition: None,
    })
});

/// The state `expand_alias` closes over in Python.
struct Expander<'a> {
    ast: &'a Ast,
    type_resolutions: &'a IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
    source_order: IndexMap<Id<TypeDef>, usize>,
    canonical_aliases: IndexMap<Id<TypeDef>, Arc<ResolvedType>>,
    stack: Vec<Id<TypeDef>>,
    stack_positions: IndexMap<Id<TypeDef>, usize>,
    reported_cycles: HashSet<BTreeSet<Id<TypeDef>>>,
    diagnostics: Vec<Arc<Diagnostic>>,
    /// [`MAX_ALIAS_EXPANSION_DEPTH`] less the caller's frames.
    limit: usize,
}

/// Python's `expand_alias` or relation schema `infer` recursion exceeded the interpreter's
/// recursion limit: the analysis is refused with PIE-S2006 (`recursion_limit_diagnostic`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepthExceeded;

/// The most aliases `expand_alias` holds on its stack at once that the oracle
/// accepts, measured on CPython 3.13.13 (each nested alias is one Python frame):
/// `check`, `emit-sql` and `explain` of a file accept 988 and raise RecursionError
/// at 989 (blueprint 3.5: Rust refuses no less). A caller deeper in Python refuses
/// sooner: it runs the analysis inside [`with_caller_frames`].
pub const MAX_ALIAS_EXPANSION_DEPTH: usize = 988;

thread_local! {
    /// The Python frames the analysis's callers hold above `check`'s.
    static CALLER_FRAMES: Cell<usize> = const { Cell::new(0) };
}

/// The Python frames the analysis's callers hold above `check`'s ([`with_caller_frames`]).
pub fn caller_frames() -> usize {
    CALLER_FRAMES.get()
}

/// Run `analysis` as a Python caller `frames` frames deeper than `check`'s, whose
/// RecursionError spends them from [`MAX_ALIAS_EXPANSION_DEPTH`] and the relation schema
/// bound (r19 4.1: no native bound above the oracle's). Nested calls add up, as frames do.
pub fn with_caller_frames<T>(frames: usize, analysis: impl FnOnce() -> T) -> T {
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            CALLER_FRAMES.set(self.0);
        }
    }
    let outer = CALLER_FRAMES.get();
    let _restore = Restore(outer);
    CALLER_FRAMES.set(outer + frames);
    analysis()
}

impl Expander<'_> {
    fn expand_alias(
        &mut self,
        definition: Id<TypeDef>,
    ) -> Result<Arc<ResolvedType>, DepthExceeded> {
        if let Some(existing) = self.canonical_aliases.get(&definition) {
            return Ok(existing.clone());
        }
        if let Some(&cycle_start) = self.stack_positions.get(&definition) {
            let cycle: Vec<Id<TypeDef>> = self.stack[cycle_start..].to_vec();
            let cycle_key: BTreeSet<Id<TypeDef>> = cycle.iter().copied().collect();
            if !self.reported_cycles.contains(&cycle_key) {
                let anchor = *cycle
                    .iter()
                    .min_by_key(|member| self.source_order[*member])
                    .expect("a cycle has a member");
                self.diagnostics.push(_cycle_diagnostic(self.ast, anchor));
                self.reported_cycles.insert(cycle_key);
            }
            for member in cycle {
                self.canonical_aliases
                    .insert(member, _UNKNOWN_EXPANSION.clone());
            }
            return Ok(_UNKNOWN_EXPANSION.clone());
        }
        if self.stack.len() >= self.limit {
            return Err(DepthExceeded);
        }
        self.stack_positions.insert(definition, self.stack.len());
        self.stack.push(definition);
        let direct = self.type_resolutions[&self.ast.get(definition).base].clone();
        let canonical = if direct.kind == TypeKind::TypeAlias {
            self.expand_alias(alias_target(self.ast, &direct))?
        } else {
            direct
        };
        self.stack.pop();
        self.stack_positions.shift_remove(&definition);
        Ok(self
            .canonical_aliases
            .entry(definition)
            .or_insert(canonical)
            .clone())
    }
}

/// `direct.definition`, asserted to be a `TypeDef`.
fn alias_target(ast: &Ast, direct: &ResolvedType) -> Id<TypeDef> {
    direct
        .definition
        .and_then(|raw| ast.cast::<TypeDef>(raw))
        .expect("a TYPE_ALIAS resolution names its TypeDef")
}

/// py: `semantic/type_aliases.py:14`: expand all resolved type expressions to canonical
/// terminal types.
///
/// # Errors
/// [`DepthExceeded`] where Python raises RecursionError.
pub fn expand_type_aliases(
    ast: &Ast,
    script: Id<Script>,
    type_symbols: &IndexMap<String, Definition>,
    type_resolutions: &IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
) -> Result<
    (
        IndexMap<Id<TypeExpr>, Arc<ResolvedType>>,
        Vec<Arc<Diagnostic>>,
    ),
    DepthExceeded,
> {
    let aliases: Vec<Id<TypeDef>> = ast
        .get(script)
        .definitions
        .iter()
        .filter_map(|definition| match definition {
            Definition::TypeDef(id) if type_symbols.get(&ast.get(*id).name) == Some(definition) => {
                Some(*id)
            }
            _ => None,
        })
        .collect();
    let mut expander = Expander {
        ast,
        type_resolutions,
        source_order: aliases
            .iter()
            .enumerate()
            .map(|(index, alias)| (*alias, index))
            .collect(),
        canonical_aliases: IndexMap::new(),
        stack: Vec::new(),
        stack_positions: IndexMap::new(),
        reported_cycles: HashSet::new(),
        diagnostics: Vec::new(),
        limit: MAX_ALIAS_EXPANSION_DEPTH.saturating_sub(CALLER_FRAMES.get()),
    };
    for alias in &aliases {
        expander.expand_alias(*alias)?;
    }
    let mut expansions = IndexMap::new();
    for (type_expr, direct) in type_resolutions {
        let expansion = if direct.kind == TypeKind::TypeAlias {
            expander.expand_alias(alias_target(ast, direct))?
        } else {
            direct.clone()
        };
        expansions.insert(*type_expr, expansion);
    }
    Ok((expansions, expander.diagnostics))
}

/// py: `semantic/type_aliases.py:83`: one alias cycle at its earliest participating target.
pub fn _cycle_diagnostic(ast: &Ast, definition: Id<TypeDef>) -> Arc<Diagnostic> {
    let node = ast.get(definition);
    Arc::new(Diagnostic::new(
        "PIE-S2003",
        Severity::Error,
        format!("Type alias cycle involving {}", node.name),
        span_location(ast, node.base.raw()),
        None,
    ))
}
