//! Offline emission of one read-only, verified project statement.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::project_sql_emission::EmissionOutcome;
use super::project_sql_emission_cli::{_emission_failure, _normalized_failure};
use super::project_sql_emission_contract::{
    _error, _object, Blocker, BlockerSubject, InputError, member, str_of,
};
use pietto_ast::ast_nodes::Ast;
use pietto_diag::errors::Diagnostic;
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan as Plan, ProjectSQLPlanRef as Ref};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification as Checked;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Available;
pub use pietto_sql::sql::warehouse::Dialect;
use pyvalue::json::Value;
use std::sync::Arc;

/// Kept distinct from every live execution artifact.
pub struct Emission {
    pub(super) document: Vec<u8>,
    pub(super) diagnostics: Vec<Arc<Diagnostic>>,
}

fn refused(message: &str) -> Arc<EmissionOutcome> {
    let mut errors = Vec::new();
    _error(&mut errors, None, message, false);
    _emission_failure("INPUT_REJECTED", &[], &errors)
}

pub(super) fn checks_refused() -> Arc<EmissionOutcome> {
    refused("Warehouse SQL compilation accepts tables and queries only.")
}

fn representation(value: &Value, path: &str, errors: &mut Vec<Arc<InputError>>) -> bool {
    let count = errors.len();
    let Some(items) = _object(
        value,
        &["storage", "nullable", "domain"],
        Some(path),
        errors,
    ) else {
        return false;
    };
    for name in ["storage", "domain"] {
        let child = format!("{path}/{name}");
        if let Some(keys) = _object(member(items, name), &["kind"], Some(&child), errors)
            && str_of(member(keys, "kind")).is_none_or(str::is_empty)
        {
            _error(errors, Some(&child), "Expected a nonempty kind.", false);
        }
    }
    if !matches!(member(items, "nullable"), Value::Bool(_)) {
        _error(
            errors,
            Some(&format!("{path}/nullable")),
            "Expected a Boolean.",
            false,
        );
    }
    errors.len() == count
}

fn blocked(checked: &Checked, detail: &str, message: &str) -> Arc<EmissionOutcome> {
    let mut b = Blocker::new("PIE-B1003", detail, BlockerSubject::Other, None);
    b.suggestion = Some(message.to_owned());
    _normalized_failure(
        "BLOCKED",
        &checked.completed.diagnostics,
        &[],
        &[Arc::new(b)],
        None,
    )
}

mod lowering;
use super::project_sql_emission::{
    checked_diagnostics, object, source_record, statement_diagnostic_values,
};
use super::project_sql_emission_contract::{
    MAX_ARTIFACT_BYTES, MAX_INPUT_BYTES, RawBinding, bind_sources, canonical, contract_header,
    get_member, is_str, read_contract,
};
use pietto_ast::ast_nodes::Definition;
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowFieldNullability as Nulls,
};
use pietto_project_core::_project::module_carrier::ProjectLogicalModule;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_project_core::_project::project_once::query_members;
use pietto_project_core::_project::trusted_source::ProjectSource;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OwnerDefinition;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot;
use pietto_semantic::semantic::source_connectors::connector_target;
use pietto_sql::sql::warehouse::{self, Kind, Select};
use pyvalue::json::Key;
use std::collections::HashMap;

fn string(s: &str) -> Value {
    Value::Str(s.into())
}

fn describe(d: Dialect, field: &Value, ty: &ProjectResolvedType, nulls: Nulls) -> Option<Kind> {
    let k = Kind::named(&ty.name, ty.digits).ok()?;
    let decimal;
    let (storage, domain) = match (d, k) {
        (Dialect::Snowflake, Kind::Int) => ("NUMBER(19,0)", "int64"),
        (Dialect::BigQuery, Kind::Int) => ("INT64", "int64"),
        (_, Kind::Int) => ("BIGINT", "int64"),
        (Dialect::BigQuery, Kind::Text) => ("STRING", "utf8"),
        (_, Kind::Text) => ("VARCHAR", "utf8"),
        (Dialect::BigQuery, Kind::Bool) => ("BOOL", "boolean"),
        (_, Kind::Bool) => ("BOOLEAN", "boolean"),
        (_, Kind::Date) => ("DATE", "date"),
        (_, Kind::Decimal { precision, scale }) => {
            let kind = match d {
                Dialect::Snowflake => "NUMBER",
                Dialect::BigQuery => "NUMERIC",
                Dialect::Trino | Dialect::Redshift => "DECIMAL",
            };
            decimal = format!("{kind}({precision},{scale})");
            (decimal.as_str(), "decimal")
        }
    };
    let expected = match nulls {
        Nulls::Nullable => true,
        Nulls::NonNull => false,
        Nulls::Unknown => return None,
    };
    let holds = |key, kind| {
        get_member(field, key)
            .and_then(|v| get_member(v, "kind"))
            .is_some_and(|v| is_str(v, kind))
    };
    (holds("storage", storage)
        && holds("domain", domain)
        && matches!(get_member(field,"nullable"),Some(Value::Bool(v)) if *v==expected))
    .then_some(k)
}

struct Table {
    name: String,
    fields: Vec<(String, Kind)>,
}

type Tables = HashMap<Arc<Ref>, Table>;

pub(super) struct Mapping {
    ordinal: usize,
    pub(super) field: String,
    pub(super) column: String,
    kind: Kind,
}

/// Bind every entry to a source declaration, including unused ones. Physical
/// lineage and emission must reject the same mismatched warehouse mappings.
pub(super) fn bindings<'d>(
    d: Dialect,
    ast: &Ast,
    modules: &[Arc<ProjectLogicalModule>],
    root: &ProjectIRQueryBlockSnapshot,
    plan: Option<&Plan>,
    doc: &'d [(Key, Value)],
) -> Result<Vec<RawBinding<'d, Option<Mapping>>>, Vec<Arc<InputError>>> {
    let mut errors = Vec::new();
    if let Some(target) = contract_header(doc, |name| name == d.family(), &mut errors)
        && !is_str(member(target, "release"), "offline")
    {
        _error(
            &mut errors,
            Some("target/release"),
            "Expected the offline target profile.",
            false,
        );
    }
    let mut bound = bind_sources(
        ast,
        modules,
        root,
        plan,
        doc,
        "relation_rows",
        representation,
        |ordinal, items, field| {
            let logical = &field.evidence.resolved_type;
            if logical.kind != ProjectResolvedTypeKind::Builtin {
                return None;
            }
            Some(Mapping {
                ordinal,
                field: field.evidence.name.to_string(),
                column: str_of(member(items, "column"))?.to_owned(),
                kind: describe(
                    d,
                    member(items, "representation"),
                    logical,
                    field.effective_nullability,
                )?,
            })
        },
        &mut errors,
    );
    if !errors.is_empty() {
        return Err(errors);
    }
    if !bound.environment.is_empty() {
        _error(
            &mut errors,
            Some("environment"),
            "Use an empty warehouse environment.",
            false,
        );
    }
    for raw in &mut bound.sources {
        let here = format!("sources/{}", raw.position);
        let mut problem = |at: &str, message: &str| {
            _error(&mut errors, Some(&format!("{here}/{at}")), message, false);
        };
        let premises = bound
            .raw_sources
            .get(raw.position)
            .and_then(|s| get_member(s, "premises"));
        if !matches!(premises, Some(Value::Array(items)) if items.is_empty()) {
            problem("premises", "Use an empty warehouse premise list.");
        }
        let name = format!("{}.{}", raw.namespace, raw.name);
        if raw.name.contains('.') {
            problem(
                "relation",
                "Use one or two namespace components and a simple table name.",
            );
        } else if let Err(reason) = d.table(&name) {
            problem("relation", reason);
        }
        let connector = match &raw.owner.definition {
            OwnerDefinition::Definition(Definition::SourceDef(source)) => {
                connector_target(ast, ast.get(*source).connector)
            }
            _ => (None, None),
        };
        let matches = connector
            .1
            .as_deref()
            .is_some_and(|s| s == name || (!s.contains('.') && s == raw.name));
        if connector.0 != Some(d.family()) || !matches {
            problem(
                "relation",
                "The connector and contract must name the same warehouse table.",
            );
        }
        if let Some(i) = raw.fields.iter().position(Option::is_none) {
            problem(
                &format!("fields/{i}/representation"),
                "The representation must match the field's type, nullability and target storage. Only Int, Text, Bool, Date and Decimal(p, s) with up to 18 digits and 9 places have one. Leave other fields out of the shape.",
            );
            continue;
        }
        raw.fields
            .sort_by_key(|field| field.as_ref().map(|f| f.ordinal));
        if raw.fields.len() != raw.shape_width {
            problem("fields", "Map each source field exactly once.");
        }
        if let Err(reason) = d.check_names(raw.fields.iter().flatten().map(|f| f.column.as_str())) {
            problem("fields", reason);
        }
    }
    if errors.is_empty() {
        Ok(bound.sources)
    } else {
        Err(errors)
    }
}

fn bind(
    d: Dialect,
    ast: &Ast,
    checked: &Checked,
    plan: &Plan,
    document: &Value,
) -> Result<Tables, Arc<EmissionOutcome>> {
    let mut errors = Vec::new();
    let invalid = |errors: &[Arc<InputError>]| {
        _emission_failure("INPUT_REJECTED", &checked.completed.diagnostics, errors)
    };
    let Some(doc) = _object(
        document,
        &["format", "target", "sources", "environment"],
        None,
        &mut errors,
    ) else {
        return Err(invalid(&errors));
    };
    let bound = bindings(
        d,
        ast,
        &checked.completed.semantic_result.modules,
        &checked.analysis_bundle.root(),
        Some(plan),
        doc,
    )
    .map_err(|e| invalid(&e))?;
    let mut sources = HashMap::new();
    for raw in bound {
        let name = format!("{}.{}", raw.namespace, raw.name);
        let fields = raw
            .fields
            .into_iter()
            .flatten()
            .map(|f| (f.column, f.kind))
            .collect();
        sources.insert(Arc::as_ptr(&raw.owner), Table { name, fields });
    }
    let mut inputs = Tables::new();
    for source in &plan.sources {
        let owner = source.source.owner();
        let Some(table) = sources.remove(&Arc::as_ptr(&owner)) else {
            let name = occ_def_name(ast, &owner.definition).unwrap_or_default();
            return Err(refused(&format!(
                "The contract has no entry for source {name}."
            )));
        };
        inputs.insert(source.r#ref.clone(), table);
    }
    Ok(inputs)
}

/// Publish only after the planned exports and physical output columns agree.
fn document(
    d: Dialect,
    ast: &Ast,
    checked: &Checked,
    plan: &Plan,
    contract: Value,
    steps: &[Select],
) -> warehouse::Result<Vec<u8>> {
    use pietto_project_core::_project::module_graph::REQUEST_MODULE;
    let semantic = &checked.completed.semantic_result;
    let owner = &checked.selected_owner;
    let module = usize::try_from(owner.module_position)
        .ok()
        .and_then(|i| semantic.modules.get(i))
        .ok_or("Missing module.")?;
    let name = occ_def_name(ast, &owner.definition).ok_or("Missing query owner.")?;
    let sources = semantic
        .trusted_source_snapshots
        .iter()
        .map(|s| match s {
            ProjectSource::ProjectOverlaySource(o) if o.identity().path == REQUEST_MODULE => {
                Some(object(vec![
                    ("module", string(REQUEST_MODULE)),
                    ("sha256", string(&o.sha256())),
                    ("byte_count", Value::Int(o.byte_count().into())),
                ]))
            }
            _ => source_record(s),
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("Expected trusted project inputs.")?;
    let output = steps.last().ok_or("Missing statement outputs.")?;
    if output.columns.len() != plan.exports.len() {
        return Err("Incomplete projection.");
    }
    let mut columns = Vec::new();
    for (i, (export, (label, expr))) in plan.exports.iter().zip(&output.columns).enumerate() {
        let logical = &export.field.evidence.resolved_type;
        if export.identity.name != *label
            || logical.kind != ProjectResolvedTypeKind::Builtin
            || Kind::named(&logical.name, logical.digits)? != expr.kind
        {
            return Err("Output type or column identity mismatch.");
        }
        let parameters = match expr.kind {
            Kind::Decimal { precision, scale } => object(vec![
                ("precision", Value::Int(precision.into())),
                ("scale", Value::Int(scale.into())),
            ]),
            _ => Value::Null,
        };
        let nullable = match export.field.effective_nullability {
            Nulls::NonNull => false,
            Nulls::Nullable => true,
            Nulls::Unknown => return Err("Unknown output nullability."),
        };
        columns.push(object(vec![
            ("ordinal", Value::Int((i as i64).into())),
            ("label", string(label)),
            (
                "logical_type",
                object(vec![
                    ("kind", string("builtin")),
                    ("name", string(&logical.name)),
                    ("parameters", parameters),
                ]),
            ),
            ("nullable", Value::Bool(nullable)),
        ]));
    }
    let mut parameters = Vec::with_capacity(plan.parameters.len());
    for p in &plan.parameters {
        if !Arc::ptr_eq(owner, &p.owner)
            || usize::try_from(p.ordinal).ok() != Some(parameters.len())
        {
            return Err("Query parameter identity mismatch.");
        }
        let kind = Kind::named(&p.tag, p.value_type.digits)?;
        // Even an unread declaration must have a target representation.
        kind.parameter_type(d)?;
        parameters.push(kind);
    }
    let (sql, uses) = warehouse::render(d, steps, &parameters)?;
    let number = |n: usize| Value::Int((n as i64).into());
    let mut parameter_uses = Vec::with_capacity(uses.len());
    for (i, usage) in uses.into_iter().enumerate() {
        parameter_uses.push(object(vec![
            ("use", number(i)),
            (
                "owner",
                object(vec![
                    ("kind", string("parameter")),
                    ("parameter", number(usage.parameter)),
                ]),
            ),
            ("server_index", number(i + 1)),
            ("physical_type", string(usage.physical_type)),
            (
                "range",
                object(vec![
                    ("start", number(usage.range.start)),
                    ("end", number(usage.range.end)),
                ]),
            ),
        ]));
    }
    let empty = || Value::Array(Vec::new());
    let mut members = vec![
        ("format", string("pietto.warehouse-sql.v1")),
        ("status", string("VERIFIED")),
        (
            "target",
            object(vec![
                ("family", string(d.family())),
                ("release", string("offline")),
                ("environment", empty()),
            ]),
        ),
        (
            "request",
            object(vec![
                (
                    "owner",
                    object(vec![
                        ("module", Value::Str(module.path.clone())),
                        ("kind", string(owner.identity.declaration_kind.value())),
                        ("name", string(name)),
                    ]),
                ),
                ("sources", Value::Array(sources)),
                ("contract", contract),
                ("literal_policy", string(checked.literal_policy.value())),
            ]),
        ),
        ("sql", string(&sql)),
        ("fixed_values", empty()),
        ("parameter_uses", Value::Array(parameter_uses)),
        ("columns", Value::Array(columns)),
        ("ranges", empty()),
        (
            "requirements",
            Value::Array(vec![object(vec![("kind", string("offline_only"))])]),
        ),
        ("diagnostics", statement_diagnostic_values(ast, checked)),
    ];
    members.extend(query_members(ast, &checked.completed, owner));
    let mut bytes = canonical(&object(members)).map_err(|_| "Cannot serialize warehouse SQL.")?;
    bytes.push(b'\n');
    if bytes.len() as i64 > MAX_ARTIFACT_BYTES {
        return Err("Warehouse document is too large.");
    }
    Ok(bytes)
}

pub(super) fn emit(
    d: Dialect,
    ast: &Ast,
    checked: &Checked,
    data: &[u8],
    rewrites: bool,
    live: bool,
) -> Result<Emission, Arc<EmissionOutcome>> {
    let shape = |message| blocked(checked, "query_shape_not_admitted", message);
    if live {
        return Err(shape("Warehouse SQL is compile-only."));
    }
    if !checked.verified() {
        return Err(shape("The project plan did not verify."));
    }
    if data.len() as i64 > MAX_INPUT_BYTES {
        return Err(refused("The emission contract is too large."));
    }
    let (contract, _) = read_contract(data).map_err(|message| refused(&message))?;
    let Available::ProjectSQLPlan(plan) = &checked.plan else {
        return Err(shape("A concrete query plan is required."));
    };
    if !matches!(
        checked.literal_policy,
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::PreserveLiterals
    ) {
        return Err(blocked(
            checked,
            "literal_policy_not_admitted",
            "Use --literal-policy preserve.",
        ));
    }
    if rewrites {
        return Err(blocked(
            checked,
            "rewrite_rules_not_admitted",
            "Use v2 or turn rewrites off.",
        ));
    }
    let tables = bind(d, ast, checked, plan, &contract)?;
    let steps = lowering::lower(ast, plan, &tables).map_err(shape)?;
    let document = document(d, ast, checked, plan, contract, &steps).map_err(shape)?;
    Ok(Emission {
        document,
        diagnostics: checked_diagnostics(ast, checked, &checked.completed.diagnostics),
    })
}
