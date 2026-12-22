//! Mirror of `pietto._builtin_shadows` (`src/pietto/_builtin_shadows.py`, 110 lines; Pietto 191f0eed).
//!
//! The two `ContextVar`s (`_CONCAT_FILES`, `_IMPORTED`) become the explicit
//! per-call [`ShadowScope`] (blueprint 3.3): `builtin_shadows(...)` returns
//! the scope the Python `with` block opens, and every reader takes it. The
//! opener also [`ShadowScope::enter`]s it, so a reader that holds no scope
//! reads the open one ([`ShadowScope::current`], the `ContextVar` read);
//! outside a `with` block that is [`ShadowScope::default`].

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::{Ast, Definition, FunctionDef, Id, NodeId, Script, Span};

/// py: `_builtin_shadows.py:22`
pub const _SHADOWABLE: &[&str] = &["Float", "Text", "concat", "max", "min"];

/// The state of `_CONCAT_FILES` and `_IMPORTED` for one analysis.
#[derive(Debug, Clone, Default)]
pub struct ShadowScope {
    /// `_CONCAT_FILES`: the files of the analyzed scripts that declare a callable `concat`.
    pub concat_files: BTreeSet<Option<Arc<pyvalue::PyStr>>>,
    /// `_IMPORTED`: `None` outside `builtin_shadows` (the frozenset default,
    /// which `copy_imported` leaves alone), else the set it grows, shared by
    /// every clone of the scope as the one Python set is.
    pub imported: Option<Rc<RefCell<IndexSet<Span>>>>,
    /// The defs the analyzed scripts declare, by name and span, which a misspelled call in the
    /// same file may mean (`expressions::near_name`).
    pub callables: Vec<(String, Span)>,
}

thread_local! {
    /// The scope of the innermost open `with builtin_shadows(...)` block.
    static CURRENT: RefCell<ShadowScope> = RefCell::new(ShadowScope::default());
}

impl ShadowScope {
    /// The open scope, as Python reads `_CONCAT_FILES` and `_IMPORTED`.
    #[must_use]
    pub fn current() -> Self {
        CURRENT.with(|scope| scope.borrow().clone())
    }

    /// Open this scope until the guard drops (the `with` block).
    #[must_use]
    pub fn enter(&self) -> ShadowGuard {
        ShadowGuard(Some(CURRENT.with(|scope| scope.replace(self.clone()))))
    }
}

/// Restores the enclosing scope on drop (the `ContextVar` reset).
pub struct ShadowGuard(Option<ShadowScope>);

impl Drop for ShadowGuard {
    fn drop(&mut self) {
        if let Some(previous) = self.0.take() {
            CURRENT.with(|scope| *scope.borrow_mut() = previous);
        }
    }
}

fn definition_name(ast: &Ast, item: Definition) -> Option<&str> {
    match item {
        Definition::FunctionDef(id) => Some(&ast.get(id).name),
        Definition::ConstraintDef(id) => Some(&ast.get(id).name),
        Definition::DeriveDef(id) => Some(&ast.get(id).name),
        _ => None,
    }
}

fn node_span(ast: &Ast, raw: NodeId) -> &Span {
    ast.node(raw).span().expect("an ast_nodes Node has a span")
}

/// py: `_builtin_shadows.py:38` — the builtin call names that a callable `script` declares keeps.
pub fn shadowed_builtin_names(ast: &Ast, script: Id<Script>) -> BTreeSet<String> {
    let script = ast.get(script);
    let mut names: BTreeSet<String> = script
        .definitions
        .iter()
        .filter_map(|&item| definition_name(ast, item))
        .filter(|name| _SHADOWABLE.contains(name))
        .map(str::to_owned)
        .collect();
    names.extend(
        script
            .relationship_templates
            .iter()
            .map(|&item| &ast.get(item).name)
            .filter(|name| _SHADOWABLE.contains(&name.as_str()))
            .cloned(),
    );
    names
}

/// py: `_builtin_shadows.py:52` — the scope `with builtin_shadows(*scripts, defs=..., imported=...)` opens.
pub fn builtin_shadows(
    ast: &Ast,
    defs: &[Id<FunctionDef>],
    imported: impl IntoIterator<Item = Span>,
    scripts: &[Id<Script>],
) -> ShadowScope {
    let mut concat_files = BTreeSet::new();
    let def = |id: Id<FunctionDef>| (ast.get(id).name.clone(), ast.get(id).span.clone());
    let mut callables: Vec<(String, Span)> = defs.iter().map(|&id| def(id)).collect();
    for &script in scripts {
        for &item in &ast.get(script).definitions {
            if let Definition::FunctionDef(id) = item {
                callables.push(def(id));
            }
        }
        if !shadowed_builtin_names(ast, script).contains("concat") {
            continue;
        }
        let node = ast.get(script);
        for item in &node.definitions {
            concat_files.insert(node_span(ast, item.raw()).path.clone());
        }
        for &item in &node.relationship_templates {
            concat_files.insert(ast.get(item).span.path.clone());
        }
    }
    for &item in defs {
        let item = ast.get(item);
        if item.name == "concat" {
            concat_files.insert(item.span.path.clone());
        }
    }
    ShadowScope {
        concat_files,
        imported: Some(Rc::new(RefCell::new(imported.into_iter().collect()))),
        callables,
    }
}

/// py: `_builtin_shadows.py:81` — whether `node` is written, inside the
/// scope, in a file that declares a callable `concat`, and is no node of an imported body.
pub fn in_concat_file(scope: &ShadowScope, ast: &Ast, node: NodeId) -> bool {
    scope.concat_files.contains(&node_span(ast, node).path) && !imported_node(scope, ast, node)
}

/// py: `_builtin_shadows.py:88`
pub fn imported_node(scope: &ShadowScope, ast: &Ast, node: NodeId) -> bool {
    scope
        .imported
        .as_ref()
        .is_some_and(|nodes| nodes.borrow().contains(node_span(ast, node)))
}

/// py: `_builtin_shadows.py:95` — inside the scope, keep the copy at `copy`
/// of `original` a node of an imported body if `original` is one or, with
/// `imported`, it is a node of a relationship body another module declares.
pub fn copy_imported(scope: &ShadowScope, ast: &Ast, original: NodeId, copy: Span, imported: bool) {
    if let Some(nodes) = &scope.imported {
        let keep = imported || nodes.borrow().contains(node_span(ast, original));
        if keep {
            nodes.borrow_mut().insert(copy);
        }
    }
}

/// py: `_builtin_shadows.py:107` — the nodes of imported def bodies, inside the scope.
pub fn imported_nodes(scope: &ShadowScope) -> IndexSet<Span> {
    scope
        .imported
        .as_ref()
        .map(|nodes| nodes.borrow().clone())
        .unwrap_or_default()
}
