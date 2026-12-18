//! Forge fixtures of the pcore group (L5 forge ports, `stage2/lanes/L5-FORGE-INDEX.md` §3):
//! projects written from source text and the pipeline stages the Python helpers call
//! (`check_project_parse_only` -> `build_empty_project_semantic_result` ->
//! `build_project_completed_semantic_result`), `replace!` (Python's `dataclasses.replace`), the
//! list mutators that forge a collection field, and `assert_py_err!` (`pytest.raises(..., match=)`).
//!
//! Each forge binary of the group declares `#[macro_use] mod forge;` before its submodules.
#![allow(dead_code, unused_macros)] // each test binary uses part of it

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::Ast;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::{
    ProjectParseCheckResult, ProjectSemanticResult, build_empty_project_semantic_result,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
};

/// The `pietto.toml` the Python helpers write unless a test names its own.
pub const SCHEMA_V2: &str = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";

/// Python's `dataclasses.replace(base, field=value, ...)`: a clone with the fields set, then the
/// type's `__post_init__` (with its extra arguments after `=>`, such as the AST arena), so the
/// result is `Result<T, PyError>`. `base` is a `&T` (`&*arc` for an `Arc<T>`). A validator that
/// returns `Result` or `()` and one that panics with `"ValueError: ..."` (the IR carriers) both map
/// to `Err` ([`py_panic`]). Plain assignment on a clone, without this macro, is Python's
/// `object.__setattr__` (no validation).
///
/// ```ignore
/// replace!(&*stage; aggregate_contexts = forged)
/// replace!(&*model => &ast; relation_row_schemas = schemas)
/// ```
macro_rules! replace {
    ($base:expr $(=> $($arg:expr),+)? ; $($field:ident = $value:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut forged = ::std::clone::Clone::clone($base);
        $(forged.$field = $value;)*
        crate::forge::py_panic(|| {
            crate::forge::Validated::validated(forged.__post_init__($($($arg),+)?))
        })
        .and_then(|checked| checked)
        .map(|()| forged)
    }};
}

/// `pytest.raises(Kind, match=pattern)`: `result` is an `Err` whose kind is one of the kinds
/// (`ValueError`, or `TypeError | ValueError` for `(TypeError, ValueError)`) and whose message
/// the regex `pattern` finds (`re.search`). Without a pattern, only the kind is checked.
macro_rules! assert_py_err {
    ($result:expr, $($kind:ident)|+ $(, $pattern:expr)? $(,)?) => {{
        let error: ::pyvalue::PyError = match $result {
            Ok(_) => panic!("expected {} at {}:{}", stringify!($($kind)|+), file!(), line!()),
            Err(error) => error,
        };
        assert!(
            [$(::pyvalue::PyErrorKind::$kind),+].contains(&error.kind),
            "{:?} is not {}: {}",
            error.kind,
            stringify!($($kind)|+),
            error.message,
        );
        $(
            let pattern: &str = $pattern;
            assert!(
                ::regex::Regex::new(pattern).expect("a regex").is_match(&error.message),
                "{:?} does not match {:?}",
                error.message,
                pattern,
            );
        )?
        error
    }};
}

/// A validator's outcome: `Result<(), PyError>` as is, `()` as `Ok`.
pub trait Validated {
    fn validated(self) -> Result<(), pyvalue::PyError>;
}
impl Validated for () {
    fn validated(self) -> Result<(), pyvalue::PyError> {
        Ok(())
    }
}
impl Validated for Result<(), pyvalue::PyError> {
    fn validated(self) -> Result<(), pyvalue::PyError> {
        self
    }
}

/// Run `f`; a panic whose message reads `"<Kind>: <message>"` (the crates' image of a Python
/// raise in an infallible builder or validator) becomes `Err(PyError)` of that kind. Any other
/// panic keeps its whole text under `KitUnsupported`, so `assert_py_err!` reports it.
pub fn py_panic<T>(f: impl FnOnce() -> T) -> Result<T, pyvalue::PyError> {
    use pyvalue::PyErrorKind as K;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|payload| {
        let text = (payload.downcast_ref::<String>().cloned())
            .or_else(|| {
                payload
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_owned())
            })
            .unwrap_or_default();
        let kinds = [
            ("ValueError", K::ValueError),
            ("TypeError", K::TypeError),
            ("RecursionError", K::RecursionError),
            ("OverflowError", K::OverflowError),
        ];
        (kinds.iter())
            .find_map(|(name, kind)| {
                let message = text.strip_prefix(name)?.strip_prefix(": ")?;
                Some(pyvalue::PyError {
                    kind: *kind,
                    message: message.to_owned(),
                })
            })
            .unwrap_or(pyvalue::PyError {
                kind: K::KitUnsupported,
                message: text,
            })
    })
}

/// A project directory under the test target's temporary dir, unique per call (process id and a
/// counter: tests run in parallel threads and share names).
pub struct Project {
    pub root: PathBuf,
}

impl Project {
    /// `files` (project-relative path, text), and `pietto.toml` = [`SCHEMA_V2`] unless named.
    pub fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let bytes: Vec<(&str, &[u8])> = (files.iter())
            .map(|(path, text)| (*path, text.as_bytes()))
            .collect();
        Self::bytes(name, &bytes)
    }

    /// As [`Project::new`] with raw bytes (an invalid UTF-8 source, ...).
    pub fn bytes(name: &str, files: &[(&str, &[u8])]) -> Self {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("forge_{}_{name}_{call}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = Self { root };
        if !files.iter().any(|(path, _)| *path == "pietto.toml") {
            project.write("pietto.toml", SCHEMA_V2.as_bytes());
        }
        for (path, data) in files {
            project.write(path, data);
        }
        project
    }

    /// Write (or overwrite) one project-relative file, creating its directories.
    pub fn write(&self, path: &str, data: &[u8]) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("dirs");
        std::fs::write(path, data).expect("a file");
    }

    /// `check_project_parse_only(root)` into a fresh arena.
    pub fn parse(&self) -> Stages {
        let mut ast = Ast::new();
        let parsed = self.parse_into(&mut ast);
        Stages { ast, parsed }
    }

    /// `check_project_parse_only(root)` into a shared arena (results of several projects that one
    /// test grafts into each other live in one arena, as Python's objects live in one heap).
    pub fn parse_into(&self, ast: &mut Ast) -> Arc<ProjectParseCheckResult> {
        check_project_parse_only(
            ast,
            &StrOrPath::Path(self.root.clone()),
            None,
            &BTreeSet::new(),
        )
    }

    /// Parsed (asserted ok) and given its empty semantic result.
    pub fn semantic(&self) -> (Stages, Arc<ProjectSemanticResult>) {
        let mut stages = self.parse();
        assert!(stages.parsed.ok(), "{:?}", stages.parsed.diagnostics);
        let semantic = stages.semantic().expect("semantic");
        (stages, semantic)
    }

    /// Parsed, semantic and completed (asserted concrete).
    pub fn completed(&self) -> (Stages, Arc<ProjectConcreteCompletedSemanticResult>) {
        let (mut stages, semantic) = self.semantic();
        let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
            build_project_completed_semantic_result(&mut stages.ast, &semantic)
                .expect("complete project")
        else {
            panic!("not concrete")
        };
        (stages, completed)
    }

    pub fn path(&self) -> &Path {
        &self.root
    }
}

/// One call's arena and its parse result; later stages borrow the arena.
pub struct Stages {
    pub ast: Ast,
    pub parsed: Arc<ProjectParseCheckResult>,
}

impl Stages {
    /// `build_empty_project_semantic_result(parsed)`.
    pub fn semantic(&mut self) -> Result<Arc<ProjectSemanticResult>, pyvalue::PyError> {
        build_empty_project_semantic_result(&mut self.ast, &self.parsed)
    }

    /// `build_empty_project_semantic_result` of a forged parse result, in this arena.
    pub fn semantic_of(
        &mut self,
        parsed: ProjectParseCheckResult,
    ) -> Result<Arc<ProjectSemanticResult>, pyvalue::PyError> {
        build_empty_project_semantic_result(&mut self.ast, &Arc::new(parsed))
    }
}

/// `ProjectSemanticResult(root, config_path, compilation_mode=mode)`: every other field at its
/// Python default (no model, no modules, no sidecars). Callers set fields on it and run
/// `__post_init__` (or use `replace!`).
pub fn semantic_result(
    root: Option<Arc<pietto_project_core::_project::model::ProjectRoot>>,
    config_path: Option<Arc<pietto_project_core::_project::model::ProjectConfigPath>>,
    compilation_mode: ProjectCompilationMode,
) -> ProjectSemanticResult {
    ProjectSemanticResult {
        root,
        config_path,
        model: None,
        diagnostics: Vec::new(),
        compilation_mode,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
        trusted_source_snapshots: Vec::new(),
        module_catalogs: None,
        module_exports: None,
        module_bindings: None,
        module_graph: None,
        module_diagnostic_facts: None,
        module_type_source_resolutions: None,
        module_relation_resolutions: None,
        module_semantic_facts: None,
        module_attribution_facts: None,
        module_package_identity_facts: None,
        module_inspection_facts: None,
        nested_relation_facts: None,
    }
}

// List mutators: the forged value of each Python collection op (`remove`, `add`, `empty`,
// `reorder`, `graft`) on a `Vec`/`Arc<[T]>` field (slices; `.into()` for an `Arc<[T]>`).

/// `items[1:]`.
pub fn drop_first<T: Clone>(items: &[T]) -> Vec<T> {
    items[1..].to_vec()
}

/// `items[:-1]`.
pub fn drop_last<T: Clone>(items: &[T]) -> Vec<T> {
    items[..items.len() - 1].to_vec()
}

/// `(*items, items[0])`.
pub fn dup_first<T: Clone>(items: &[T]) -> Vec<T> {
    let mut forged = items.to_vec();
    forged.push(items[0].clone());
    forged
}

/// `tuple(reversed(items))`.
pub fn reversed<T: Clone>(items: &[T]) -> Vec<T> {
    items.iter().rev().cloned().collect()
}

/// `()`.
pub fn emptied<T>(_items: &[T]) -> Vec<T> {
    Vec::new()
}

/// `items` with positions `i` and `j` exchanged.
pub fn swapped<T: Clone>(items: &[T], i: usize, j: usize) -> Vec<T> {
    let mut forged = items.to_vec();
    forged.swap(i, j);
    forged
}

/// `items` with entry `i` replaced by `f(items[i])`.
pub fn with_entry<T: Clone>(items: &[T], i: usize, f: impl FnOnce(&T) -> T) -> Vec<T> {
    let mut forged = items.to_vec();
    forged[i] = f(&items[i]);
    forged
}

/// `(other[0], *items[1:])`: the first entry grafted from another structure.
pub fn graft_from<T: Clone>(items: &[T], other: &[T]) -> Vec<T> {
    with_entry(items, 0, |_| other[0].clone())
}

#[test]
fn list_mutators_forge_as_python() {
    let items = [1, 2, 3];
    assert_eq!(drop_first(&items), [2, 3]);
    assert_eq!(drop_last(&items), [1, 2]);
    assert_eq!(dup_first(&items), [1, 2, 3, 1]);
    assert_eq!(reversed(&items), [3, 2, 1]);
    assert_eq!(emptied(&items), Vec::<i32>::new());
    assert_eq!(swapped(&items, 0, 2), [3, 2, 1]);
    assert_eq!(with_entry(&items, 1, |x| x * 10), [1, 20, 3]);
    assert_eq!(graft_from(&items, &[9]), [9, 2, 3]);
    let refused: Result<(), pyvalue::PyError> = Err(pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: "must be acyclic".to_owned(),
    });
    assert_py_err!(refused, TypeError | ValueError, "be acyc");
    let raised =
        py_panic(|| -> () { panic!("ValueError: Project IR actual-use graph must be acyclic.") });
    assert_py_err!(
        raised,
        ValueError,
        "^Project IR actual-use graph must be acyclic[.]$"
    );
    assert!(matches!(py_panic(|| 1), Ok(1)));
}

/// `ProjectSemanticModel(root=ProjectRoot("."), config_path=ProjectConfigPath("pietto.toml"),
/// inputs=inputs, catalog=ProjectSemanticCatalog())`: every map empty, an empty dependency graph.
pub fn semantic_model(
    inputs: Vec<Arc<pietto_project_core::_project::model::ProjectParsedInput>>,
) -> pietto_project_core::_project::model::ProjectSemanticModel {
    use pietto_project_core::_project::model::*;
    ProjectSemanticModel {
        root: Arc::new(ProjectRoot {
            path: pyvalue::PyStr::from("."),
        }),
        config_path: Arc::new(ProjectConfigPath {
            path: "pietto.toml".to_owned(),
        }),
        inputs,
        catalog: Arc::new(ProjectSemanticCatalog {
            type_symbols: Default::default(),
            relation_symbols: Default::default(),
            callable_symbols: Default::default(),
        }),
        type_resolutions: Default::default(),
        source_shape_resolutions: Default::default(),
        relation_resolutions: Default::default(),
        source_row_schemas: Default::default(),
        relation_row_schemas: Default::default(),
        relation_row_schema_states: Default::default(),
        relation_let_scope_facts: Default::default(),
        relation_row_dependency_graphs: Default::default(),
        relation_row_lineages: Default::default(),
        relation_dependency_graph: Arc::new(ProjectRelationDependencyGraph {
            nodes: Vec::new(),
            edges: Vec::new(),
            cycles: Vec::new(),
        }),
        relation_aggregate_result_facts: Default::default(),
        relation_window_result_facts: Default::default(),
    }
}

/// `_derived_definition(parse_result, name)`: the table or query `name` of the parsed inputs.
pub fn derived_definition(
    ast: &Ast,
    parsed: &ProjectParseCheckResult,
    name: &str,
) -> pietto_project_core::py::TableDefOrQueryDef {
    use pietto_ast::ast_nodes::Definition;
    use pietto_project_core::py::TableDefOrQueryDef;
    (parsed.parsed_inputs.iter())
        .flat_map(|input| ast.get(input.script).definitions.iter())
        .find_map(|definition| match definition {
            Definition::TableDef(id) if ast.get(*id).name == name => {
                Some(TableDefOrQueryDef::TableDef(*id))
            }
            Definition::QueryDef(id) if ast.get(*id).name == name => {
                Some(TableDefOrQueryDef::QueryDef(*id))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Derived relation not found: {name}"))
}

/// `_source_definition(parse_result, name)`.
pub fn source_definition(
    ast: &Ast,
    parsed: &ProjectParseCheckResult,
    name: &str,
) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef> {
    use pietto_ast::ast_nodes::Definition;
    (parsed.parsed_inputs.iter())
        .flat_map(|input| ast.get(input.script).definitions.iter())
        .find_map(|definition| match definition {
            Definition::SourceDef(id) if ast.get(*id).name == name => Some(*id),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Source definition not found: {name}"))
}
