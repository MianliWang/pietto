//! Mirror of `pietto._project_explain.relation_columns` (`src/pietto/_project_explain/relation_columns.py`, 388 lines; Pietto 191f0eed).
//!
//! `explain --project` routes every project here and writes `pietto.project-relation-columns.v1`
//! (native only, PC2.09): the row field facts the completed project semantics hold for each table
//! and query of a schema version 2 project, failing closed when a fact is absent. A schema-4
//! package root is admitted as its package tree and lists the tables and queries of its root
//! package's modules. Any other configuration fails with exit 2 and the errors `check --project`
//! reports, and schema version 1 with a refusal of its own.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_ast::ast_nodes::Ast;
use pietto_cli_text::cli_json::{json_opt_str, json_str};
use pietto_diag::errors::{Diagnostic, SourceLocation};
use pietto_project_core::_project::model::{
    NESTED_RELATION_TYPE_NAME, ProjectDiscoveryError, ProjectDiscoveryErrorKind,
    ProjectResolvedTypeKind, ProjectRowField, ProjectSymbolKind,
    build_empty_project_semantic_result_at,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_project_core::_project::module_package_compilation::{
    _dependency_package, ProjectPackageCompilation,
};
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result_at,
};
use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as Entry;
use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape;
use pyvalue::json::{DumpsOptions, Key, Value, dumps};
use pyvalue::{PyErrorKind, PyStr, catch_type_or_value_error};

use crate::_project::check::{
    _has_errors, ProjectAdmission, parse_with_checks, project_recursion_limit_diagnostic,
};
use crate::_project::constants::ConstantSetting;
use crate::_project::json_v2::{
    _cli_error_to_json_dict, _diagnostic_to_json_dict, RelatedLocations, module_related_locations,
};
use crate::py::ProjectParseCheckResultOrProjectSemanticResult as Either;

/// py: `_project_explain/relation_columns.py:51`
pub const FORMAT: &str = "pietto.project-relation-columns.v1";

/// py: `_project_explain/relation_columns.py:52`
pub const _KINDS: &[&str] = &["table", "query"];

/// py: `_project_explain/relation_columns.py:53`
fn _type_kind(kind: ProjectResolvedTypeKind) -> Option<&'static str> {
    use ProjectResolvedTypeKind as K;
    Some(match kind {
        K::Builtin => "builtin",
        K::TypeAlias => "type_alias",
        K::Enum => "enum",
        K::Shape => "shape",
        K::Unknown => "unknown",
        _ => return None,
    })
}

/// py: `_project_explain/relation_columns.py:61`: the kinds whose type object names the module
/// that declares the type.
fn _declared(kind: ProjectResolvedTypeKind) -> Option<ProjectSymbolKind> {
    match kind {
        ProjectResolvedTypeKind::Enum => Some(ProjectSymbolKind::Enum),
        ProjectResolvedTypeKind::Shape => Some(ProjectSymbolKind::Shape),
        _ => None,
    }
}

/// py: `_project_explain/relation_columns.py:67`
fn _unavailable() -> Arc<ProjectDiscoveryError> {
    Arc::new(ProjectDiscoveryError {
        kind: ProjectDiscoveryErrorKind::ProjectResource,
        message: "Project relation columns are unavailable.".to_owned(),
        path: None,
    })
}

/// py: `_project_explain/relation_columns.py:73`: a fact the view needs is absent, so it
/// publishes no columns.
#[derive(Debug, Clone, Copy)]
pub struct _Unavailable;

/// py: `_project_explain/relation_columns.py:78`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationColumn {
    pub name: String,
    pub kind: String,
    pub type_name: Option<String>,
    pub nullability: String,
    pub element: Option<Vec<Arc<RelationColumn>>>,
    pub type_module: Option<PyStr>,
}

/// py: `_project_explain/relation_columns.py:91`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationColumns {
    pub module: PyStr,
    pub kind: String,
    pub name: String,
    pub columns: Vec<Arc<RelationColumn>>,
}

/// py: `_project_explain/relation_columns.py:101`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectRelationColumnsResult {
    pub exit_code: i64,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub related: Vec<Vec<Arc<SourceLocation>>>,
    pub cli_errors: Vec<Arc<ProjectDiscoveryError>>,
    pub relations: Option<Vec<Arc<RelationColumns>>>,
}

/// py: `_project_explain/relation_columns.py:115`: list the columns of every table and query of
/// one schema 2 project. Native only: of a schema-4 package root, those of its root package's
/// modules; schema version 1 is refused.
pub fn build_project_relation_columns(
    root: &Path,
    settings: &[ConstantSetting],
) -> Arc<ProjectRelationColumnsResult> {
    let (ast, completed, parsed, diagnostics, related) = match checked_project(root, settings) {
        Ok(checked) => checked,
        Err(result) => return result,
    };
    match _relations(&ast, &completed, parsed.package_compilation.as_deref()) {
        Ok(relations) => _result(0, &diagnostics, &related, &[], Some(&relations)),
        Err(_Unavailable) => _result(2, &diagnostics, &related, &[_unavailable()], None),
    }
}

/// A schema 2 project or a schema-4 package root whose check `explain --project` passed: its
/// arena, completed semantics, parse result, diagnostics and their related locations. Otherwise
/// the failed view, which carries the exit code, diagnostics and errors `check --project` reports.
pub type CheckedProject = (
    Ast,
    Arc<ProjectConcreteCompletedSemanticResult>,
    Arc<pietto_project_core::_project::model::ProjectParseCheckResult>,
    Vec<Arc<Diagnostic>>,
    RelatedLocations,
);

/// The check `explain --project` runs (see [`CheckedProject`]).
///
/// # Errors
/// The failed view of a project that does not check.
pub fn checked_project(
    root: &Path,
    settings: &[ConstantSetting],
) -> Result<CheckedProject, Arc<ProjectRelationColumnsResult>> {
    checked_project_but(root, settings, &BTreeSet::new())
}

/// [`checked_project`] without the modules in `excluded`.
///
/// # Errors
/// As [`checked_project`].
pub fn checked_project_but(
    root: &Path,
    settings: &[ConstantSetting],
    excluded: &BTreeSet<PyStr>,
) -> Result<CheckedProject, Arc<ProjectRelationColumnsResult>> {
    let mut ast = Ast::new();
    // 0.2.3's Python frames at `load_project_config` on the `explain --project` path, kept as the
    // depth threshold: the console script, `main`, `_main`, `_run_explain_command`,
    // `_run_project_explain`, `_run_project_relation_columns`, this, `check_project_parse_only`
    // and `_check_project_parse_only`.
    let (parsed, checks) = parse_with_checks(
        &mut ast,
        &crate::py::StrOrPath::Path(root.to_path_buf()),
        excluded,
        1000 - 9,
        ProjectAdmission::RelationColumns,
        settings,
    );
    let mut related =
        module_related_locations(&Either::ProjectParseCheckResult(Arc::clone(&parsed)));
    if !parsed.errors.is_empty() {
        return Err(_result(
            2,
            &parsed.diagnostics,
            &related,
            &parsed.errors,
            None,
        ));
    }
    if parsed.compilation_mode != ProjectCompilationMode::ExplicitModules {
        // Schema version 1 stops after its selection, before any source is read, and is refused
        // whole. A mounted package tree parses as explicit modules, and a refused front half
        // returned above.
        let flat = Arc::new(ProjectDiscoveryError {
            kind: ProjectDiscoveryErrorKind::ConfigSchema,
            message: "explain --project reads a schema version 2 explicit-module project or a \
                      schema version 4 package-root project. Use check --project for this \
                      schema version 1 project, or set schema_version = 2 and declare the names \
                      a file uses from another file with import and export."
                .to_owned(),
            path: Some(PyStr::from("pietto.toml")),
        });
        return Err(_result(2, &[], &RelatedLocations::new(), &[flat], None));
    }
    if !parsed.ok() {
        return Err(_result(1, &parsed.diagnostics, &related, &[], None));
    }
    // Python's `except RecursionError`, with the related locations its try had set.
    let recursion = |ast: &Ast, related: &RelatedLocations| {
        let diagnostics: IndexSet<Arc<Diagnostic>> = parsed
            .diagnostics
            .iter()
            .cloned()
            .chain([project_recursion_limit_diagnostic(ast, &parsed)])
            .collect();
        _result(1, &Vec::from_iter(diagnostics), related, &[], None)
    };
    // Python's `except (TypeError, ValueError)` also catches what a step raises as a panic.
    // Python's frame depth at `build_empty_project_semantic_result` here, as the completion's.
    let semantic = match catch_type_or_value_error(|| {
        build_empty_project_semantic_result_at(&mut ast, &parsed, 8)
    }) {
        Ok(semantic) => semantic,
        Err(error) if error.kind == PyErrorKind::RecursionError => {
            return Err(recursion(&ast, &related));
        }
        Err(error) if matches!(error.kind, PyErrorKind::TypeError | PyErrorKind::ValueError) => {
            return Err(_result(
                2,
                &parsed.diagnostics,
                &related,
                &[_unavailable()],
                None,
            ));
        }
        Err(error) => panic!("{error}"),
    };
    related.extend(module_related_locations(&Either::ProjectSemanticResult(
        Arc::clone(&semantic),
    )));
    // Python's frame depth at `build_project_completed_semantic_result` here: this is the 7th.
    let completed = catch_type_or_value_error(|| {
        build_project_completed_semantic_result_at(&mut ast, &semantic, 8)
    });
    let (completed, ok, mut found) = match completed {
        Err(error) if error.kind == PyErrorKind::RecursionError => {
            return Err(recursion(&ast, &related));
        }
        // The completion returns only RecursionError: this is a TypeError or ValueError.
        Err(_) => {
            return Err(_result(
                2,
                &parsed.diagnostics,
                &related,
                &[_unavailable()],
                None,
            ));
        }
        Ok(ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed)) => {
            let (ok, found) = (completed.ok, completed.diagnostics.clone());
            (Some(completed), ok, found)
        }
        Ok(ProjectCompletedSemanticResult::ProjectNonConcreteCompletedSemanticResult(
            completed,
        )) => (None, completed.ok, completed.diagnostics.clone()),
    };
    // A project's check blocks are checked with it, as check --project checks them.
    let checked = checks.map_or_else(Vec::new, |checks| {
        checks.diagnostics(&mut ast, &mut found).0
    });
    let ok = ok && !_has_errors(&checked);
    // As check --project reports them: a diagnostic equal to an earlier one once, at its first
    // position.
    let diagnostics: Vec<Arc<Diagnostic>> = parsed
        .diagnostics
        .iter()
        .cloned()
        .chain(found)
        .chain(checked)
        .collect::<IndexSet<_>>()
        .into_iter()
        .collect();
    let Some(completed) = completed.filter(|_| ok) else {
        return Err(_result(1, &diagnostics, &related, &[], None));
    };
    Ok((ast, completed, parsed, diagnostics, related))
}

/// py: `_project_explain/relation_columns.py:180`: the tables and queries that emit-sql --project
/// selects, in its order. Native only: on a package root (`compilation`) a dependency package's
/// owners are left out, as emit-sql --project --all leaves them out.
///
/// # Errors
/// [`_Unavailable`] when a column's facts are absent.
pub fn _relations(
    ast: &Ast,
    completed: &ProjectConcreteCompletedSemanticResult,
    compilation: Option<&ProjectPackageCompilation>,
) -> Result<Vec<Arc<RelationColumns>>, _Unavailable> {
    let overlay = &completed.effective_outputs;
    let modules = &completed.semantic_result.modules;
    let paths: BTreeSet<&PyStr> = modules.iter().map(|module| &module.path).collect();
    assert_eq!(overlay.owners.len(), overlay.entries.len());
    let mut relations = Vec::new();
    for (owner, entry) in overlay.owners.iter().zip(&overlay.entries) {
        let kind = owner.identity.declaration_kind.value();
        let module = usize::try_from(owner.module_position).expect("a module position");
        if owner.block_local()
            || !_KINDS.contains(&kind)
            || _dependency_package(compilation, &modules[module].path).is_some()
        {
            continue;
        }
        let fields = row_fields(entry)?;
        relations.push(Arc::new(RelationColumns {
            module: modules[module].path.clone(),
            kind: kind.to_owned(),
            name: occ_def_name(ast, &owner.definition)
                .expect("a table or query has a name")
                .to_owned(),
            columns: fields
                .iter()
                .map(|item| _column(item, &paths, true))
                .collect::<Result<_, _>>()?,
        }));
    }
    Ok(relations)
}

/// The columns of a completed table or query, in order.
///
/// # Errors
/// [`_Unavailable`] for one without a known row.
pub(crate) fn row_fields(entry: &Entry) -> Result<Vec<Arc<ProjectRowField>>, _Unavailable> {
    Ok(match entry {
        Entry::ProjectExistingEffectiveOutput(entry) => match &entry.output.row_shape {
            ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => shape
                .fields
                .iter()
                .map(|item| Arc::clone(&item.evidence))
                .collect(),
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape) => shape
                .fields
                .iter()
                .map(|item| Arc::clone(&item.evidence))
                .collect(),
        },
        Entry::ProjectCompletedEffectiveOutput(entry) => schema_fields(&entry.schema)?,
        Entry::ProjectCompletedSetOutput(entry) => schema_fields(&entry.schema)?,
        Entry::ProjectCompletedValuesOutput(entry) => schema_fields(&entry.schema)?,
        // A terminal entry under an ok completion.
        _ => return Err(_Unavailable),
    })
}

fn schema_fields(
    schema: &pietto_project_core::_project::model::ProjectRowSchema,
) -> Result<Vec<Arc<ProjectRowField>>, _Unavailable> {
    if schema.is_unknown {
        return Err(_Unavailable);
    }
    Ok(schema.fields.values().cloned().collect())
}

/// py: `_project_explain/relation_columns.py:220`
///
/// # Errors
/// [`_Unavailable`] when the field's type facts are absent.
pub fn _column(
    field: &ProjectRowField,
    paths: &BTreeSet<&PyStr>,
    nested: bool,
) -> Result<Arc<RelationColumn>, _Unavailable> {
    let resolved = &field.resolved_type;
    if resolved.kind == ProjectResolvedTypeKind::NestedRelation {
        let Some(descriptor) = resolved.nested.as_ref().filter(|_| nested) else {
            return Err(_Unavailable);
        };
        return Ok(Arc::new(RelationColumn {
            name: field.name.clone(),
            kind: "collection".to_owned(),
            type_name: None,
            nullability: field.nullability.value().to_owned(),
            element: Some(
                descriptor
                    .element_fields
                    .iter()
                    .map(|item| _column(&item.field, paths, false))
                    .collect::<Result<_, _>>()?,
            ),
            type_module: None,
        }));
    }
    let type_name = match resolved.kind {
        // An output that is None in every row, or reads one.
        ProjectResolvedTypeKind::Unknown => "None",
        _ => resolved.name.as_str(),
    };
    let Some(kind) = _type_kind(resolved.kind).filter(|_| type_name != NESTED_RELATION_TYPE_NAME)
    else {
        return Err(_Unavailable);
    };
    let mut module = None;
    if let Some(declared) = _declared(resolved.kind) {
        // The declaration the check resolved the type to, past imports and alias chains.
        let Some(symbol) = resolved.symbol.as_ref().filter(|symbol| {
            symbol.kind == declared && symbol.name == resolved.name && paths.contains(&symbol.path)
        }) else {
            return Err(_Unavailable);
        };
        module = Some(symbol.path.clone());
    }
    Ok(Arc::new(RelationColumn {
        name: field.name.clone(),
        kind: kind.to_owned(),
        type_name: Some(type_name.to_owned()),
        nullability: field.nullability.value().to_owned(),
        element: None,
        type_module: module,
    }))
}

/// py: `_project_explain/relation_columns.py:262`: keep every document UTF-8: a source path
/// that is not valid UTF-8 and that the document would name fails it with project_path, as
/// project emission does.
pub fn _result(
    exit_code: i64,
    diagnostics: &[Arc<Diagnostic>],
    related: &RelatedLocations,
    cli_errors: &[Arc<ProjectDiscoveryError>],
    relations: Option<&[Arc<RelationColumns>]>,
) -> Arc<ProjectRelationColumnsResult> {
    let (mut exit_code, mut relations) = (exit_code, relations.map(<[_]>::to_vec));
    let mut pairs: Vec<(Arc<Diagnostic>, Vec<Arc<SourceLocation>>)> = diagnostics
        .iter()
        .map(|item| {
            (
                Arc::clone(item),
                related.get(item).unwrap_or(&item.related).clone(),
            )
        })
        .collect();
    let places = relations
        .iter()
        .flatten()
        .map(|relation| Some(&relation.module))
        .chain(pairs.iter().flat_map(|(item, locations)| {
            std::iter::once(&item.location)
                .chain(locations)
                .map(|location| location.path.as_ref())
        }))
        .chain(cli_errors.iter().map(|error| error.path.as_ref()));
    let unnamed = places.flatten().find(|path| !_utf8(path)).cloned();
    let mut cli_errors = cli_errors.to_vec();
    if let Some(unnamed) = unnamed {
        (exit_code, relations) = (2, None);
        pairs.retain(|(item, locations)| {
            std::iter::once(&item.location)
                .chain(locations)
                .all(|location| location.path.as_ref().is_none_or(_utf8))
        });
        let quoted = dumps(&Value::Str(unnamed), &DumpsOptions::default()).expect("a str dumps");
        let mut kept: Vec<Arc<ProjectDiscoveryError>> = Vec::new();
        for error in cli_errors.iter().cloned().chain([Arc::new(ProjectDiscoveryError {
            kind: ProjectDiscoveryErrorKind::ProjectPath,
            message: format!(
                "Project source path must be valid UTF-8 to list relation columns: {}; rename it.",
                quoted.as_str().expect("ensure_ascii output")
            ),
            path: None,
        })]) {
            let error = match error.path.as_ref() {
                Some(path) if !_utf8(path) => Arc::new(ProjectDiscoveryError {
                    path: None,
                    ..(*error).clone()
                }),
                _ => error,
            };
            if !kept.contains(&error) {
                kept.push(error);
            }
        }
        cli_errors = kept;
    }
    let (diagnostics, related): (Vec<_>, Vec<_>) = pairs
        .into_iter()
        .map(|(item, locations)| {
            let plain = _utf8(&item.message) && item.suggestion.as_ref().is_none_or(_utf8);
            let item = match plain {
                true => item,
                false => Arc::new(Diagnostic {
                    message: _escaped(&item.message),
                    suggestion: item.suggestion.as_ref().map(_escaped),
                    ..(*item).clone()
                }),
            };
            (item, locations)
        })
        .unzip();
    Arc::new(ProjectRelationColumnsResult {
        exit_code,
        diagnostics,
        related,
        // A discovery message is text (a `String`), so it needs no escaping.
        cli_errors,
        relations,
    })
}

/// py: `_project_explain/relation_columns.py:376`: `text.encode("utf-8")` succeeds.
fn _utf8(text: &PyStr) -> bool {
    text.as_str().is_some()
}

/// py: `_project_explain/relation_columns.py:384`: text whose characters UTF-8 cannot hold,
/// such as the \udcff of a file name byte, shown as escapes.
fn _escaped(text: &PyStr) -> PyStr {
    let bytes = pyvalue::codec::encode_utf8(text, pyvalue::codec::Errors::BackslashReplace)
        .expect("backslashreplace encodes every str");
    PyStr::from(String::from_utf8(bytes).expect("backslashreplace output is UTF-8"))
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

/// py: `_project_explain/relation_columns.py:333`: the canonical JSON document: sorted keys, no
/// spaces, one final newline.
pub fn serialize_project_relation_columns(result: &ProjectRelationColumnsResult) -> Vec<u8> {
    let relations = result.relations.as_ref().map_or(Value::Null, |relations| {
        Value::Array(
            relations
                .iter()
                .map(|relation| {
                    object(vec![
                        (
                            "columns",
                            Value::Array(
                                relation
                                    .columns
                                    .iter()
                                    .map(|item| _column_json(item))
                                    .collect(),
                            ),
                        ),
                        ("kind", json_str(&relation.kind)),
                        ("module", json_str(&relation.module)),
                        ("name", json_str(&relation.name)),
                    ])
                })
                .collect(),
        )
    });
    let document = object(vec![
        (
            "cli_errors",
            Value::Array(
                result
                    .cli_errors
                    .iter()
                    .map(|item| _cli_error_to_json_dict(item))
                    .collect(),
            ),
        ),
        (
            "diagnostics",
            Value::Array(
                result
                    .diagnostics
                    .iter()
                    .zip(&result.related)
                    .map(|(item, locations)| _diagnostic_to_json_dict(item, locations))
                    .collect(),
            ),
        ),
        ("format", json_str(FORMAT)),
        ("ok", Value::Bool(result.relations.is_some())),
        ("relations", relations),
    ]);
    let options = DumpsOptions {
        ensure_ascii: false,
        sort_keys: true,
        allow_nan: false,
        compact: true,
    };
    let text = dumps(&document, &options).unwrap_or_else(|error| panic!("{error}"));
    let mut bytes = text
        .as_str()
        .expect("a relation columns document holds no surrogate")
        .as_bytes()
        .to_vec();
    bytes.push(b'\n');
    bytes
}

/// py: `_project_explain/relation_columns.py:367`
pub fn _column_json(column: &RelationColumn) -> Value {
    let mut column_type = vec![
        ("kind", json_str(&column.kind)),
        ("name", json_opt_str(column.type_name.as_deref())),
    ];
    if let Some(module) = &column.type_module {
        column_type.push(("module", json_str(module)));
    }
    if let Some(element) = &column.element {
        column_type.push((
            "element",
            Value::Array(element.iter().map(|item| _column_json(item)).collect()),
        ));
    }
    object(vec![
        ("name", json_str(&column.name)),
        ("nullability", json_str(&column.nullability)),
        ("type", object(column_type)),
    ])
}
