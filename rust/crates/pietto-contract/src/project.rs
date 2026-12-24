//! The project as `draft` and `check` read it: each source's selector, connector, shape fields
//! and shape keys, from the checked project that `emit-sql --project` also reads, and the
//! emission contract bound to those sources by the emitter's own reader.

use std::path::Path;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Definition, Expr, LiteralValue, NameOrDotted, Node, ShapeItem};
use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pietto_emit::_project::project_sql_emission_cli::{
    _EmissionContext, _prepare_contract_context,
};
use pietto_emit::_project::project_sql_emission_contract::{
    _object, InputError, Premise, bind_sources, is_str, member, read_contract, str_of,
};
use pietto_emit::_project::{project_duckdb_contract, project_sqlite_contract};
use pietto_project_core::_project::model::{ProjectResolvedTypeKind, ProjectRowFieldNullability};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OwnerDefinition;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::types::Logical;

/// One field of a source's shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeField {
    pub name: String,
    /// `None` for a type no contract storage describes, such as an enum.
    pub logical: Option<Logical>,
    pub nullable: bool,
}

/// One `unique(...)` of a source's shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeKey {
    pub name: String,
    pub fields: Vec<String>,
}

/// One source declaration of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSource {
    pub module: String,
    pub name: String,
    /// The connector's target: `postgres`, `mysql`, `sqlite` or `duckdb`.
    pub family: Option<&'static str>,
    /// The connector's string: a table name or an Arrow key.
    pub relation: Option<String>,
    pub fields: Vec<ShapeField>,
    pub keys: Vec<ShapeKey>,
}

/// One entry of an emission contract, as the emitter's reader bound it.
#[derive(Debug, Clone)]
pub struct ContractEntry {
    /// Its position in `sources`.
    pub position: usize,
    /// Index into [`Project::sources`].
    pub source: usize,
    pub namespace: String,
    pub name: String,
    /// (ordinal, field name, column, representation) in contract order.
    pub fields: Vec<(usize, String, String, Value)>,
    /// The raw entry, kept as it was read.
    pub raw: Value,
}

/// The emission contract of the project, read and bound.
#[derive(Debug, Clone)]
pub struct Contract {
    pub entries: Vec<ContractEntry>,
    pub environment: Vec<Value>,
    pub premises: Vec<Arc<Premise>>,
}

/// The checked project.
pub struct Project {
    pub sources: Vec<ProjectSource>,
    pub context: Arc<_EmissionContext>,
}

/// The release each target's contract names.
#[must_use]
pub fn release(dialect: &str) -> &'static str {
    match dialect {
        "postgres" => pietto_emit::postgres_release!(),
        "mysql" => pietto_emit::mysql_release!(),
        "duckdb" => project_duckdb_contract::RELEASE,
        _ => project_sqlite_contract::RELEASE,
    }
}

/// The `scan` each target's contract names.
#[must_use]
pub fn scan(dialect: &str) -> &'static str {
    if dialect == "duckdb" {
        project_duckdb_contract::SCAN
    } else {
        "relation_rows"
    }
}

fn connector(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: &Expr,
) -> (Option<&'static str>, Option<String>) {
    let Expr::CallExpr(call) = expression else {
        return (None, None);
    };
    let call = ast.get(*call);
    let spelling = match &call.callee {
        NameOrDotted::NameExpr(name) => ast.get(*name).name.clone(),
        NameOrDotted::DottedNameExpr(dotted) => ast.get(*dotted).parts.join("."),
    };
    let family = match spelling.as_str() {
        "postgres.table" => Some("postgres"),
        "mysql.table" => Some("mysql"),
        "sqlite.table" => Some("sqlite"),
        "duckdb.arrow" => Some("duckdb"),
        _ => None,
    };
    let relation = call
        .arguments
        .first()
        .and_then(|first| match ast.node(first.raw()) {
            Node::LiteralExpr(literal) => match &literal.value {
                LiteralValue::Str(text) => Some(text.to_string()),
                _ => None,
            },
            _ => None,
        });
    (family, relation)
}

/// Read the project at `root` as `check --project` does, with the contract file when given.
///
/// # Errors
/// The emitter's failure: the project's input errors or its diagnostics.
pub fn read_project(
    root: &Path,
    contract: Option<&PyStr>,
    dialect: &str,
) -> Result<Project, Arc<EmissionOutcome>> {
    let context = _prepare_contract_context(root, contract, dialect)?;
    let ast = &context.ast;
    let types = context
        .completed
        .semantic_result
        .module_catalogs
        .as_ref()
        .map(|set| set.catalogs.as_slice())
        .unwrap_or_default();
    let shapes: Vec<_> = types
        .iter()
        .flat_map(|catalog| &catalog.occurrences)
        .filter_map(|o| match o.definition {
            OwnerDefinition::Definition(Definition::ShapeDef(shape)) => Some(ast.get(shape)),
            _ => None,
        })
        .collect();
    let resolutions = context
        .completed
        .semantic_result
        .module_type_source_resolutions
        .as_ref();
    let root_snapshot = context.bundle.root();
    let mut sources = Vec::new();
    for owner in &root_snapshot.owners {
        let OwnerDefinition::Definition(Definition::SourceDef(def)) = &owner.definition else {
            continue;
        };
        let Some(module) = context
            .modules
            .get(usize::try_from(owner.module_position).unwrap_or(usize::MAX))
        else {
            continue;
        };
        if owner.block_local() {
            continue;
        }
        let def = ast.get(*def);
        let (family, relation) = connector(ast, &def.connector);
        let occurrences: Vec<_> = match &root_snapshot.find_owner(owner)[..] {
            [ProjectIRQueryBlockEntry::ProjectIRReusedEffectiveOutput(entry)] => {
                entry.active_properties.relational.fields.clone()
            }
            _ => Vec::new(),
        };
        let mut fields = Vec::new();
        for field in &occurrences {
            let evidence = &field.evidence;
            let resolved = &evidence.resolved_type;
            let logical = if resolved.kind == ProjectResolvedTypeKind::Builtin {
                match resolved.name.as_str() {
                    "Int" => Some(Logical::Int),
                    "Bool" => Some(Logical::Bool),
                    "Text" => Some(Logical::Text),
                    "Float" => Some(Logical::Float),
                    "Timestamp" => Some(Logical::Timestamp),
                    "Date" => Some(Logical::Date),
                    "UUID" => Some(Logical::Uuid),
                    "Bytes" => Some(Logical::Bytes),
                    "Json" => Some(Logical::Json),
                    "Decimal" => {
                        pietto_emit::_project::project_sql_emission_contract::_logical_evidence(
                            ast,
                            field,
                            resolutions,
                        )
                        .2
                        .map(|d| Logical::Decimal(d.precision, d.scale))
                    }
                    _ => None,
                }
            } else {
                None
            };
            fields.push(ShapeField {
                name: evidence.name.clone(),
                logical,
                nullable: field.effective_nullability != ProjectRowFieldNullability::NonNull,
            });
        }
        // The shape that declares the first field declares the keys.
        let first = occurrences.first().and_then(|f| f.evidence.field_def);
        let keys = shapes
            .iter()
            .find(|shape| first.is_some_and(|f| shape.items.contains(&ShapeItem::FieldDef(f))))
            .map(|shape| {
                shape
                    .uniques()
                    .into_iter()
                    .map(|unique| {
                        let unique = ast.get(unique);
                        ShapeKey {
                            name: unique.name.clone(),
                            fields: unique.field_names.clone(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        sources.push(ProjectSource {
            module: module.path.as_str().unwrap_or_default().to_owned(),
            name: def.name.clone(),
            family,
            relation,
            fields,
            keys,
        });
    }
    Ok(Project { sources, context })
}

fn input_error(kind: &str, message: &str) -> Arc<InputError> {
    Arc::new(InputError {
        kind: kind.to_owned(),
        message: message.into(),
        path: None,
    })
}

impl Project {
    fn owner_source(&self, owner: &ProjectDeclarationOccurrence) -> Option<usize> {
        let module = self
            .context
            .modules
            .get(usize::try_from(owner.module_position).ok()?)?;
        let OwnerDefinition::Definition(Definition::SourceDef(def)) = &owner.definition else {
            return None;
        };
        let name = &self.context.ast.get(*def).name;
        self.sources
            .iter()
            .position(|s| Some(s.module.as_str()) == module.path.as_str() && s.name == *name)
    }

    /// The target family the contract file names, when it names one of the four.
    #[must_use]
    pub fn contract_family(&self) -> Option<&'static str> {
        let (document, _) = read_contract(&self.context.contract_bytes).ok()?;
        let Value::Object(items) = &document else {
            return None;
        };
        let Value::Object(target) = member(items, "target") else {
            return None;
        };
        let family = str_of(member(target, "family"))?;
        crate::catalog::DIALECTS
            .iter()
            .copied()
            .find(|d| *d == family)
    }

    /// Read and bind the contract bytes the context opened, for `dialect`.
    ///
    /// # Errors
    /// The emitter's input errors (`emission_contract_schema`, `emission_selector`).
    pub fn contract(&self, dialect: &str) -> Result<Contract, Vec<Arc<InputError>>> {
        let (document, _) = read_contract(&self.context.contract_bytes)
            .map_err(|message| vec![input_error("emission_contract_schema", &message)])?;
        let mut errors = Vec::new();
        let top = ["format", "target", "sources", "environment"];
        let Some(doc) = _object(&document, &top, None, &mut errors) else {
            return Err(errors);
        };
        let target = member(doc, "target");
        let header = is_str(member(doc, "format"), "pietto.emission-contract.v1")
            && matches!(target, Value::Object(items) if items.len() == 2
                && is_str(member(items, "family"), dialect)
                && is_str(member(items, "release"), release(dialect)));
        if !header {
            let message = format!(
                "The emission contract must be pietto.emission-contract.v1 for {dialect} {}.",
                release(dialect)
            );
            return Err(vec![input_error("emission_contract_schema", &message)]);
        }
        let representation = match dialect {
            "duckdb" => project_duckdb_contract::_representation,
            "sqlite" => project_sqlite_contract::_representation,
            _ => pietto_emit::_project::project_sql_emission_contract::_representation,
        };
        let binding = bind_sources(
            &self.context.ast,
            &self.context.modules,
            &self.context.bundle.root(),
            None,
            doc,
            scan(dialect),
            representation,
            |ordinal, raw, _| {
                (
                    ordinal,
                    str_of(member(raw, "name")).unwrap_or_default().to_owned(),
                    str_of(member(raw, "column")).unwrap_or_default().to_owned(),
                    member(raw, "representation").clone(),
                )
            },
            &mut errors,
        );
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut entries = Vec::new();
        for bound in binding.sources {
            let Some(source) = self.owner_source(&bound.owner) else {
                continue;
            };
            entries.push(ContractEntry {
                position: bound.position,
                source,
                namespace: bound.namespace,
                name: bound.name,
                fields: bound.fields,
                raw: binding
                    .raw_sources
                    .get(bound.position)
                    .cloned()
                    .unwrap_or(Value::Null),
            });
        }
        Ok(Contract {
            entries,
            environment: binding.environment.to_vec(),
            premises: binding.premises,
        })
    }
}

/// A selector object.
#[must_use]
pub fn selector(source: &ProjectSource) -> Value {
    object([
        ("module", Value::Str(PyStr::from(source.module.as_str()))),
        ("kind", Value::Str(PyStr::from("source"))),
        ("name", Value::Str(PyStr::from(source.name.as_str()))),
    ])
}

/// A JSON object in the given member order.
#[must_use]
pub fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(
        members
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

/// A JSON string.
#[must_use]
pub fn string(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}
