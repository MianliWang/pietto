//! The project as `draft` and `check` read it: each source's selector, connector, shape fields
//! and shape keys, from the checked project that `emit-sql --project` also reads, and the
//! emission contract bound to those sources by the emitter's own reader.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    ComparisonExpr, Definition, DottedNameExpr, Expr, ModuleDeclarationKind, ShapeItem,
};
use pietto_emit::_project::project_sql_emission::EmissionOutcome;
use pietto_emit::_project::project_sql_emission_cli::{
    _EmissionContext, _prepare_contract_context, contract_family, inputs_context,
};
use pietto_emit::_project::project_sql_emission_contract::{
    _object, InputError, Premise, bind_sources, is_str, member, read_contract, str_of,
};
use pietto_emit::_project::{project_duckdb_contract, project_sqlite_contract};
use pietto_project_base::_project::project_compiled_schema::CompileInputs;
use pietto_project_core::_project::model::{
    ProjectNominalDeclarationIdentity, ProjectResolvedTypeKind, ProjectRowFieldNullability,
};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::trusted_source::ProjectSource as TrustedSource;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OwnerDefinition;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry;
use pietto_semantic::semantic::joins::_conjuncts;
use pietto_semantic::semantic::source_connectors::connector_target;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::check::{get, text};
use crate::types::Logical;

/// One field of a source's shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeField {
    pub name: String,
    /// `None` for a type no contract storage describes, such as a shape.
    pub logical: Option<Logical>,
    /// The labels of an `enum`, in the order of its declaration.
    pub labels: Vec<String>,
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
    /// The shape's declaration, which a relationship's parameter must name too.
    pub shape: Option<Declared>,
    /// Whether another module can import it.
    pub exported: bool,
}

/// A declaration by its module and name.
pub type Declared = (String, String);

/// A relationship between two rows whose body is nothing but equalities of their fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRelationship {
    pub module: String,
    pub name: String,
    /// The shapes of the two parameters.
    pub shapes: [Declared; 2],
    /// Each a field of the first row and the field of the second that it equals.
    pub equalities: BTreeSet<(String, String)>,
    /// Whether another module can import it.
    pub exported: bool,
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
    /// The entries that do not read and that the caller set aside ([`Project::bind_but`]): the
    /// position in `sources`, the index into [`Project::sources`] when the selector names a
    /// source, and the raw entry.
    pub aside: Vec<(usize, Option<usize>, Value)>,
    pub environment: Vec<Value>,
    pub premises: Vec<Arc<Premise>>,
}

impl Contract {
    /// Every entry of the file, those set aside included, as [`Self::aside`] holds them.
    pub fn raw(&self) -> impl Iterator<Item = (usize, Option<usize>, &Value)> {
        let bound = self.entries.iter();
        bound.map(|e| (e.position, Some(e.source), &e.raw)).chain(
            self.aside
                .iter()
                .map(|(at, source, raw)| (*at, *source, raw)),
        )
    }
}

/// The checked project.
pub struct Project {
    pub sources: Vec<ProjectSource>,
    pub relationships: Vec<ProjectRelationship>,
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

/// Read the project at `root` as `check --project` does, with the contract file when given. Each
/// selected path in `overlays` is read from that editor text instead of the disk.
///
/// # Errors
/// The emitter's failure: the project's input errors or its diagnostics.
pub fn read_project(
    root: &Path,
    contract: Option<&PyStr>,
    dialect: &str,
    overlays: &IndexMap<PyStr, String>,
) -> Result<Project, Arc<EmissionOutcome>> {
    _prepare_contract_context(root, contract, dialect, overlays).map(project)
}

/// The project that is exactly the modules and the contract of `inputs`, read from no file.
///
/// # Errors
/// As [`read_project`].
pub fn read_inputs(inputs: &CompileInputs) -> Result<Project, Arc<EmissionOutcome>> {
    inputs_context(inputs).map(project)
}

/// What `draft`, `check` and the importer read of a checked project.
fn project(context: Arc<_EmissionContext>) -> Project {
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
        let source = *def;
        let def = ast.get(source);
        let (family, relation) = connector_target(ast, def.connector);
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
                    "Instant" => Some(Logical::Instant),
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
            } else if resolved.kind == ProjectResolvedTypeKind::Enum {
                Some(Logical::Enum)
            } else {
                None
            };
            let labels = pietto_emit::_project::project_sql_emission_contract::_logical_evidence(
                ast,
                field,
                resolutions,
            )
            .3
            .map(|labels| ast.get(labels).members.clone());
            fields.push(ShapeField {
                name: evidence.name.clone(),
                logical,
                labels: labels.unwrap_or_default(),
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
            shape: resolutions
                .and_then(|r| r.find_module_path(&module.path).into_iter().next())
                .and_then(|scope| scope.find_source(ast, source).into_iter().next())
                .map(|shape| declared(&shape.target_symbol.target_identity)),
            exported: (module.parsed_input.as_ref())
                .is_some_and(|m| m.exports(ast, ModuleDeclarationKind::Source, &def.name)),
        });
    }
    let relationships = relationships(&context);
    Project {
        sources,
        relationships,
        context,
    }
}

fn declared(identity: &ProjectNominalDeclarationIdentity) -> Declared {
    let module = identity.module_path.as_str().unwrap_or_default();
    (module.to_owned(), identity.declared_name.clone())
}

/// The relationships of two rows that are only equalities, in the order of the modules.
fn relationships(context: &_EmissionContext) -> Vec<ProjectRelationship> {
    let ast = &context.ast;
    let Some(resolutions) = &(context.completed.semantic_result).module_type_source_resolutions
    else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for module in &context.modules {
        let (Some(parsed), Some(scope)) = (
            &module.parsed_input,
            resolutions
                .find_module_path(&module.path)
                .into_iter()
                .next(),
        ) else {
            continue;
        };
        for template in &ast.get(parsed.script).relationship_templates {
            let template = ast.get(*template);
            let [one, other] = template.parameters[..] else {
                continue;
            };
            let (one, other) = (ast.get(one), ast.get(other));
            let shape = |name: &str| {
                let symbols = scope.find_type_name(name);
                symbols.first().map(|s| declared(&s.target_identity))
            };
            let equality = |part: Expr| {
                let equality = ast.get(ast.cast::<ComparisonExpr>(part.raw())?);
                let field = |side: Expr| match &ast
                    .get(ast.cast::<DottedNameExpr>(side.raw())?)
                    .parts[..]
                {
                    [row, field] => Some((row.clone(), field.clone())),
                    _ => None,
                };
                let (left, right) = (field(equality.left)?, field(equality.right)?);
                if equality.operator != "==" {
                    None
                } else if left.0 == one.name && right.0 == other.name {
                    Some((left.1, right.1))
                } else if left.0 == other.name && right.0 == one.name {
                    Some((right.1, left.1))
                } else {
                    None
                }
            };
            let equalities: Option<BTreeSet<_>> = _conjuncts(ast, template.body)
                .into_iter()
                .map(equality)
                .collect();
            if let (Some(a), Some(b), Some(equalities)) =
                (shape(&one.shape_name), shape(&other.shape_name), equalities)
            {
                found.push(ProjectRelationship {
                    module: module.path.as_str().unwrap_or_default().to_owned(),
                    name: template.name.clone(),
                    shapes: [a, b],
                    equalities,
                    // No export surface holds one: calls are bound before it is built.
                    exported: parsed.exported_relationships.contains(&template.name),
                });
            }
        }
    }
    found
}

fn input_error(kind: &str, message: &str) -> Arc<InputError> {
    Arc::new(InputError {
        kind: kind.to_owned(),
        message: message.into(),
        path: None,
    })
}

impl Project {
    /// The path and text of each module, in path order; None if one has no trusted text.
    #[must_use]
    pub fn modules(&self) -> Option<Vec<(PyStr, String)>> {
        let sources = &self
            .context
            .completed
            .semantic_result
            .trusted_source_snapshots;
        let texts = sources.iter().map(|source| match source {
            TrustedSource::ProjectTrustedSourceSnapshot(source) => {
                Some((source.path(), source.source_text.clone()))
            }
            TrustedSource::ProjectOverlaySource(_) => None,
        });
        texts.collect()
    }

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
        contract_family(&self.context.contract_bytes)
    }

    /// Read and bind contract `bytes` for `dialect`. Each entry that does not read and that `aside`
    /// admits is set aside, so that the others still bind. `aside` gets the index into [`Self::sources`]
    /// of the source that the entry's selector names, if it names one: an entry whose shape
    /// changed or whose source is gone makes the whole file unreadable.
    ///
    /// # Errors
    /// The emitter's input errors (`emission_contract_schema`, `emission_selector`) for what is
    /// not set aside.
    pub fn bind_but(
        &self,
        bytes: &[u8],
        dialect: &str,
        aside: impl Fn(Option<usize>) -> bool,
    ) -> Result<Contract, Vec<Arc<InputError>>> {
        let (mut document, _) = read_contract(bytes)
            .map_err(|message| vec![input_error("emission_contract_schema", &message)])?;
        let mut errors = match self.bind(&document, dialect) {
            Ok(contract) => return Ok(contract),
            Err(errors) => errors,
        };
        let Some(Value::Array(sources)) = get_mut(&mut document, "sources") else {
            return Err(errors);
        };
        let entry = |error: &Arc<InputError>| {
            let path = error.path.as_ref()?.as_str()?.strip_prefix("sources/")?;
            path.split('/').next()?.parse::<usize>().ok()
        };
        let broken: BTreeMap<usize, Option<usize>> = errors
            .iter()
            .filter_map(|error| {
                let at = entry(error)?;
                Some((at, self.selected(sources.get(at)?)))
            })
            .filter(|(_, source)| aside(*source))
            .collect();
        errors.retain(|error| entry(error).is_none_or(|at| !broken.contains_key(&at)));
        if !errors.is_empty() {
            return Err(errors);
        }
        let (mut kept, mut set_aside) = (Vec::new(), Vec::new());
        for (at, raw) in std::mem::take(sources).into_iter().enumerate() {
            match broken.get(&at) {
                Some(source) => set_aside.push((at, *source, raw)),
                None => {
                    kept.push(at);
                    sources.push(raw);
                }
            }
        }
        let mut contract = self.bind(&document, dialect)?;
        for entry in &mut contract.entries {
            entry.position = kept.get(entry.position).copied().unwrap_or(entry.position);
        }
        contract.aside = set_aside;
        Ok(contract)
    }

    /// The source that a raw entry's selector names.
    fn selected(&self, entry: &Value) -> Option<usize> {
        let selector = get(entry, "selector")?;
        let (module, name) = (text(get(selector, "module"))?, text(get(selector, "name"))?);
        self.sources
            .iter()
            .position(|s| s.module == module && s.name == name)
    }

    /// Bind a contract document as the emitter does.
    fn bind(&self, document: &Value, dialect: &str) -> Result<Contract, Vec<Arc<InputError>>> {
        let mut errors = Vec::new();
        let top = ["format", "target", "sources", "environment"];
        let Some(doc) = _object(document, &top, None, &mut errors) else {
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
            aside: Vec::new(),
            environment: binding.environment.to_vec(),
            premises: binding.premises,
        })
    }
}

/// A member of a JSON object, to change it.
fn get_mut<'v>(value: &'v mut Value, key: &str) -> Option<&'v mut Value> {
    match value {
        Value::Object(items) => items
            .iter_mut()
            .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
            .map(|(_, v)| v),
        _ => None,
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

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    const TYPES: &str =
        "export shape Line, relationship LineOrder, relationship OrderLine, relationship Recent

shape Line:
    order_id: Int
    qty: Int

shape Order:
    id: Int
    day: Int
    order_key = unique(id)

relationship LineOrder(l: Line, o: Order): l.order_id == o.id

relationship OrderLine(o: Order, l: Line): (l.order_id == o.id) and o.day == l.qty

relationship Recent(l: Line, o: Order): l.order_id == o.id and o.day > 3

relationship Private(a, b: Line): b.qty == a.order_id
";

    #[test]
    fn a_project_in_memory_gives_its_shapes_its_exports_and_its_pure_relationships() {
        let shop = "from \"a/types.pietto\" import shape Line as Row, relationship LineOrder as Has
export relationship Has, source lines, model lines

source lines: Row = postgres.table(\"app.lines\")

source hidden: Row = postgres.table(\"app.hidden\")

model lines:
    others = hidden on others.order_id == lines.qty
";
        // A read over the path makes `hidden` no export.
        let reader = "from \"shop.pietto\" import model lines

query matched:
    from lines
    where any(o.qty > 1 for o in others)
    select order_id
";
        let inputs = CompileInputs {
            modules: vec![
                ("a/types.pietto".into(), TYPES.to_owned()),
                ("reader.pietto".into(), reader.to_owned()),
                ("shop.pietto".into(), shop.to_owned()),
            ],
            constants: Vec::new(),
            contract: Vec::new(),
            module: "shop.pietto".into(),
            kind: "query".to_owned(),
            name: "".into(),
            dialect: "postgres".to_owned(),
            literal_policy: "preserve".to_owned(),
            rewrite_rules: "v2".to_owned(),
        };
        let project = read_inputs(&inputs)
            .map_err(|outcome| format!("{:?} {:?}", outcome.cli_errors, outcome.diagnostics))
            .unwrap();
        let line = ("a/types.pietto".to_owned(), "Line".to_owned());
        assert_eq!(project.sources[0].shape, Some(line.clone()));
        let pairs = |list: &[(&str, &str)]| -> BTreeSet<_> {
            list.iter()
                .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
                .collect()
        };
        let found: Vec<_> = (project.relationships.iter())
            .map(|r| (r.name.as_str(), r.equalities.clone()))
            .collect();
        assert_eq!(
            found,
            [
                ("LineOrder", pairs(&[("order_id", "id")])),
                ("OrderLine", pairs(&[("id", "order_id"), ("day", "qty")])),
                ("Private", pairs(&[("order_id", "qty")])),
            ]
        );
        assert_eq!(project.relationships[0].shapes[0], line);
        let exported: Vec<_> = project.relationships.iter().map(|r| r.exported).collect();
        assert_eq!(exported, [true, true, false]);
        assert!(project.sources[0].exported && !project.sources[1].exported);
        assert_eq!(project.modules().unwrap(), inputs.modules);
    }
}
