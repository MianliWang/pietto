//! Mirror of `pietto._project_explain.relation_columns` (`src/pietto/_project_explain/relation_columns.py`, 388 lines; Pietto 191f0eed).
//!
//! `explain --project` routes a schema version 2 configuration here and writes
//! `pietto.project-relation-columns.v1`: the row field facts the completed project semantics hold
//! for each table and query, failing closed when a fact is absent.
//!
//! Every path and message here is a Rust `String`, so the Python checks for text UTF-8 cannot hold
//! (`_utf8`, `_escaped`) always pass and are left out.
// shortcut: a source file name that is not UTF-8 never reaches here as such; add the project_path
// refusal when the selection carries such names.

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
    build_empty_project_semantic_result,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
};
use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as Entry;
use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape;
use pyvalue::json::{DumpsOptions, Key, Value, dumps};
use pyvalue::{PyErrorKind, PyStr};

use crate::_project::check::{check_project_parse_only, project_recursion_limit_diagnostic};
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

/// py: `_project_explain/relation_columns.py:66`: internal type names that no public output shows.
pub const _SENTINELS: &[&str] = &[NESTED_RELATION_TYPE_NAME, "<unknown>"];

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
    pub type_module: Option<String>,
}

/// py: `_project_explain/relation_columns.py:91`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationColumns {
    pub module: String,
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
/// one schema 2 project.
pub fn build_project_relation_columns(root: &Path) -> Arc<ProjectRelationColumnsResult> {
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(
        &mut ast,
        &crate::py::StrOrPath::Path(root.to_path_buf()),
        None,
        &BTreeSet::new(),
    );
    let mut related =
        module_related_locations(&Either::ProjectParseCheckResult(Arc::clone(&parsed)));
    if !parsed.errors.is_empty() {
        return _result(2, &parsed.diagnostics, &related, &parsed.errors, None);
    }
    if parsed.compilation_mode != ProjectCompilationMode::ExplicitModules {
        // The routing read found schema version 2; the parse read another.
        let changed = Arc::new(ProjectDiscoveryError {
            kind: ProjectDiscoveryErrorKind::ConfigSchema,
            message: "Project configuration changed while explain --project read it.".to_owned(),
            path: Some("pietto.toml".to_owned()),
        });
        return _result(2, &parsed.diagnostics, &related, &[changed], None);
    }
    if !parsed.ok() {
        return _result(1, &parsed.diagnostics, &related, &[], None);
    }
    let semantic = match build_empty_project_semantic_result(&mut ast, &parsed) {
        Ok(semantic) => semantic,
        Err(error) if error.kind == PyErrorKind::RecursionError => {
            let diagnostics: IndexSet<Arc<Diagnostic>> = parsed
                .diagnostics
                .iter()
                .cloned()
                .chain([project_recursion_limit_diagnostic(&ast, &parsed)])
                .collect();
            return _result(1, &Vec::from_iter(diagnostics), &related, &[], None);
        }
        Err(error) if matches!(error.kind, PyErrorKind::TypeError | PyErrorKind::ValueError) => {
            return _result(2, &parsed.diagnostics, &related, &[_unavailable()], None);
        }
        Err(error) => panic!("{error}"),
    };
    related.extend(module_related_locations(&Either::ProjectSemanticResult(
        Arc::clone(&semantic),
    )));
    let (completed, ok, found) = match build_project_completed_semantic_result(&mut ast, &semantic)
    {
        ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) => {
            let (ok, found) = (completed.ok, completed.diagnostics.clone());
            (Some(completed), ok, found)
        }
        ProjectCompletedSemanticResult::ProjectNonConcreteCompletedSemanticResult(completed) => {
            (None, completed.ok, completed.diagnostics.clone())
        }
    };
    // As check --project reports them: a diagnostic equal to an earlier one once, at its first
    // position.
    let diagnostics: Vec<Arc<Diagnostic>> = parsed
        .diagnostics
        .iter()
        .cloned()
        .chain(found)
        .collect::<IndexSet<_>>()
        .into_iter()
        .collect();
    let Some(completed) = completed.filter(|_| ok) else {
        return _result(1, &diagnostics, &related, &[], None);
    };
    match _relations(&ast, &completed) {
        Ok(relations) => _result(0, &diagnostics, &related, &[], Some(&relations)),
        Err(_Unavailable) => _result(2, &diagnostics, &related, &[_unavailable()], None),
    }
}

/// py: `_project_explain/relation_columns.py:180`: the tables and queries that emit-sql --project
/// selects, in its order.
///
/// # Errors
/// [`_Unavailable`] when a column's facts are absent.
pub fn _relations(
    ast: &Ast,
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Result<Vec<Arc<RelationColumns>>, _Unavailable> {
    let overlay = &completed.effective_outputs;
    let modules = &completed.semantic_result.modules;
    let paths: BTreeSet<&str> = modules.iter().map(|module| module.path.as_str()).collect();
    assert_eq!(overlay.owners.len(), overlay.entries.len());
    let mut relations = Vec::new();
    for (owner, entry) in overlay.owners.iter().zip(&overlay.entries) {
        let kind = owner.identity.declaration_kind.value();
        if owner.block_local() || !_KINDS.contains(&kind) {
            continue;
        }
        let fields: Vec<Arc<ProjectRowField>> = match entry {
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
        };
        let module = usize::try_from(owner.module_position).expect("a module position");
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
    paths: &BTreeSet<&str>,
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
    let Some(kind) =
        _type_kind(resolved.kind).filter(|_| !_SENTINELS.contains(&resolved.name.as_str()))
    else {
        return Err(_Unavailable);
    };
    let mut module = None;
    if let Some(declared) = _declared(resolved.kind) {
        // The declaration the check resolved the type to, past imports and alias chains.
        let Some(symbol) = resolved.symbol.as_ref().filter(|symbol| {
            symbol.kind == declared
                && symbol.name == resolved.name
                && paths.contains(symbol.path.as_str())
        }) else {
            return Err(_Unavailable);
        };
        module = Some(symbol.path.clone());
    }
    Ok(Arc::new(RelationColumn {
        name: field.name.clone(),
        kind: kind.to_owned(),
        type_name: Some(resolved.name.clone()),
        nullability: field.nullability.value().to_owned(),
        element: None,
        type_module: module,
    }))
}

/// py: `_project_explain/relation_columns.py:262`
pub fn _result(
    exit_code: i64,
    diagnostics: &[Arc<Diagnostic>],
    related: &RelatedLocations,
    cli_errors: &[Arc<ProjectDiscoveryError>],
    relations: Option<&[Arc<RelationColumns>]>,
) -> Arc<ProjectRelationColumnsResult> {
    Arc::new(ProjectRelationColumnsResult {
        exit_code,
        diagnostics: diagnostics.to_vec(),
        related: diagnostics
            .iter()
            .map(|item| related.get(item).cloned().unwrap_or_default())
            .collect(),
        cli_errors: cli_errors.to_vec(),
        relations: relations.map(<[_]>::to_vec),
    })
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
