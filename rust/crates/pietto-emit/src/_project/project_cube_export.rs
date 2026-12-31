//! PostgreSQL projects and fixed SQLite reports as Cube YAML on stdout.

mod sqlite;

use std::sync::Arc;

use super::project_sql_emission_ast::{field_premise_problems, resolved_representation_problem};
use super::project_sql_emission_sets::NULLABILITY;
use pietto_argparse::Version;
use pietto_ast::ast_nodes::{Definition, Expr, NullOrder};
use pietto_project::_project::constants::ConstantSetting;
use pietto_project::_project_explain::lineage::Premise;
use pietto_project_core::_project::model::ProjectResolvedTypeKind;
use pietto_project_core::_project::module_package_compilation::_dependency_package;
use pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OwnerDefinition;
use pietto_semantic::semantic::source_connectors::identifier_valid;
use pyvalue::PyStr;
use pyvalue::json::Value;

use super::project_cube_models::{
    ALIAS_BYTES, CubeFacts, CubeModel, Includes, Member, View, cube_models, quoted, short,
};
use super::project_export::{
    ColumnLineage, Emitted, NO_LINEAGE, Report, RequestMetadata, Selected, collision, control, has,
    lineage_module_refusals, matches, member, model_description, model_lineage, select, snake_case,
    string, unmatched, write_grouping_sets, write_premises,
};
use super::project_sql_emission_cli::{
    _EmissionContext, _emission_failure, ProjectEmitResult, ReportInput, module_path, owner_name,
};
use super::project_sql_emission_contract as contract;
use super::project_sql_emission_enums as enums;

pub const INPUT: &str = "cube_input";
pub const STATEMENT: &str = "cube_statement";

pub struct ExportRequest<'a> {
    pub report: Option<ReportInput>,
    pub sqlite: bool,
    pub time_dimensions: bool,
    pub lineage: bool,
    pub project: &'a PyStr,
    pub contract: &'a PyStr,
    pub settings: &'a [ConstantSetting],
    pub module: Option<&'a PyStr>,
    pub kind: Option<&'a str>,
    pub name: Option<&'a PyStr>,
}

struct Dimension {
    name: String,
    column: String,
    storage: Option<String>,
    lineage: Option<ColumnLineage>,
}

struct Cube {
    request: Option<RequestMetadata>,
    position: (i64, i64),
    module: PyStr,
    kind: String,
    name: String,
    sql: String,
    dimensions: Vec<Dimension>,
    issues: Vec<String>,
    parameters: bool,
    description: Option<String>,
    order: Option<Vec<(String, String, NullOrder)>>,
    /// Of a statement whose GROUP BY has several.
    grouping_sets: Option<Value>,
    /// Of a statement under `--lineage`.
    premises: Option<Vec<Premise>>,
}

fn storage(representation: &Value) -> String {
    string(member(member(representation, "storage"), "kind")).to_owned()
}

fn dimension_type(storage: &str) -> Option<&'static str> {
    match storage {
        "pg_int2" | "pg_int4" | "pg_int8" | "pg_numeric" | "pg_float8" => Some("number"),
        "pg_bool" => Some("boolean"),
        "pg_text" | "pg_varchar" | "pg_char" | "pg_enum" | "pg_uuid" | "pg_date"
        | "pg_timestamp" | "pg_timestamptz" => Some("string"),
        _ => sqlite::logical_type(storage).map(|_| "string"),
    }
}

/// The cube of one selected statement; with `lineage`, what it relies on and each of its dimensions
/// reads.
fn statement(
    context: &_EmissionContext,
    selected: Selected,
    lineage: bool,
) -> Result<Cube, (String, String)> {
    let model = match selected.emitted {
        Emitted::Verified(model) => model,
        Emitted::Failed { status, text } => return Err((status, text)),
    };
    let read = lineage.then(|| model_lineage(context, &selected.owner, &model));
    let issues = matches!(read, Some(None)).then(|| NO_LINEAGE.to_owned());
    let (premises, read) = (read.flatten()).map_or((None, Vec::new()), |read| {
        (Some(read.premises), read.columns)
    });
    let mut read = read.into_iter();
    let description = model_description(&model);
    Ok(Cube {
        request: model.request,
        position: selected.position,
        module: selected.module,
        kind: selected.kind,
        name: selected.name,
        sql: String::from_utf8(model.sql).expect("VERIFIED PostgreSQL SQL"),
        dimensions: model
            .columns
            .into_iter()
            .map(|(name, representation)| Dimension {
                column: name.clone(),
                name,
                storage: (!has(&representation, "carrier")).then(|| storage(&representation)),
                lineage: read.next(),
            })
            .collect(),
        issues: issues.into_iter().collect(),
        parameters: model.parameters,
        description,
        order: model.order,
        grouping_sets: model.grouping_sets,
        premises,
    })
}

/// A source-only export has no SQL plan or ports. Read the same type evidence
/// from the bound field and apply the query emitter's PostgreSQL storage law.
fn represented(
    context: &_EmissionContext,
    field: &ProjectIROutputFieldOccurrence,
    value: &Value,
) -> bool {
    let ast = &context.ast;
    let logical = &field.evidence.resolved_type;
    let types = context
        .completed
        .semantic_result
        .module_type_source_resolutions
        .as_ref();
    let (resolution, _, decimal, enumeration) = contract::_logical_evidence(ast, field, types);
    let (Some(resolution), Some(declaration)) = (resolution, field.evidence.field_def) else {
        return false;
    };
    let declared = ast.get(declaration).type_expr;
    let Some(tag) = enums::field_tag(logical) else {
        return false;
    };
    if resolution.reference.type_expr != declared
        || resolution.canonical_kind != logical.kind
        || resolution.canonical_name != logical.name
    {
        return false;
    }
    // The intrinsic Timestamp and UUID meanings require a direct builtin.
    if matches!(logical.name.as_str(), "Timestamp" | "UUID")
        && (resolution.direct_kind != ProjectResolvedTypeKind::Builtin
            || !resolution.alias_chain.is_empty()
            || !ast.get(declared).arguments.is_empty())
    {
        return false;
    }
    resolved_representation_problem(
        tag,
        &NULLABILITY(field.effective_nullability),
        value,
        "postgres",
        decimal.as_ref().map(|d| (d.precision, d.scale)),
    )
    .is_none()
        && enums::states(ast, enumeration, value)
}

/// Bind to the verified root even for a source-only project.
fn sources(
    context: &_EmissionContext,
    request: &ExportRequest<'_>,
    report: &mut Report,
) -> Vec<Cube> {
    let (document, _) = match contract::read_contract(&context.contract_bytes) {
        Ok(doc) => doc,
        Err(message) => {
            report.rejected("emission_contract_schema", &message);
            return Vec::new();
        }
    };
    let mut errors = Vec::new();
    let top = ["format", "target", "sources", "environment"];
    let Some(doc) = contract::_object(&document, &top, None, &mut errors) else {
        report.outcome(&_emission_failure(
            "INPUT_REJECTED",
            &context.diagnostics,
            &errors,
        ));
        return Vec::new();
    };
    let target = contract::contract_header(doc, contract::server_family, &mut errors);
    if errors.is_empty()
        && !target.is_some_and(|target| {
            contract::is_str(contract::member(target, "family"), "postgres")
                && contract::is_str(
                    contract::member(target, "release"),
                    crate::postgres_release!(),
                )
        })
    {
        report.refuse(
            INPUT,
            &concat!(
                "Use an emission contract for PostgreSQL ",
                crate::postgres_release!(),
                "."
            )
            .into(),
        );
        return Vec::new();
    }
    let root = context.bundle.root();
    let binding = contract::bind_sources(
        &context.ast,
        &context.modules,
        &root,
        None,
        doc,
        "relation_rows",
        contract::_representation,
        |ordinal, field, original| {
            let value = contract::member(field, "representation");
            (
                ordinal,
                Dimension {
                    name: string(contract::member(field, "name")).to_owned(),
                    column: string(contract::member(field, "column")).to_owned(),
                    storage: Some(storage(value)),
                    lineage: None,
                },
                represented(context, original, value),
                value,
            )
        },
        &mut errors,
    );
    if !errors.is_empty() {
        report.outcome(&_emission_failure(
            "INPUT_REJECTED",
            &context.diagnostics,
            &errors,
        ));
        return Vec::new();
    }
    let mut premises = std::collections::HashMap::new();
    for premise in &binding.premises {
        if premises
            .insert((premise.scope.key(), &premise.key), &premise.value)
            .is_some_and(|other| other != &premise.value)
        {
            report.refuse(
                INPUT,
                &"The emission contract declares inconsistent premises for one scope.".into(),
            );
            return Vec::new();
        }
    }
    // Binding rejects duplicate mappings. The verified root supplies the full
    // selection and its order, including declarations absent from the contract.
    let mut sources: std::collections::HashMap<_, _> = binding
        .sources
        .into_iter()
        .map(|source| (Arc::as_ptr(&source.owner), source))
        .collect();
    let mut cubes = Vec::new();
    for owner in &root.owners {
        let OwnerDefinition::Definition(Definition::SourceDef(def)) = &owner.definition else {
            continue;
        };
        let module = module_path(&context.modules, owner);
        if _dependency_package(context.package_compilation.as_deref(), module).is_some()
            || !matches(context, owner, request.module, request.kind, request.name)
        {
            continue;
        }
        // Keep even an unmapped source in its collision bucket. A refusal
        // prevents the entire selection from reaching the YAML writer.
        let mut cube = Cube {
            request: None,
            issues: Vec::new(),
            position: (owner.module_position, owner.declaration_position),
            module: module.clone(),
            kind: "source".to_owned(),
            name: owner_name(&context.ast, owner).to_owned(),
            sql: String::new(),
            dimensions: Vec::new(),
            parameters: false,
            description: None,
            order: Some(Vec::new()),
            grouping_sets: None,
            premises: None,
        };
        let mut refuse = |reason: &str| cube.issues.push(reason.to_owned());
        if !matches!(context.ast.get(*def).connector, Expr::CallExpr(call)
            if contract::connector_family(&context.ast, call) == Some("postgres"))
        {
            refuse(" does not use postgres.table.");
        }
        let Some(source) = sources.remove(&Arc::as_ptr(owner)) else {
            refuse(" needs a relation_rows mapping in the emission contract.");
            cubes.push(cube);
            continue;
        };
        // bind_sources has checked each ordinal and its matching field identity.
        // A shape with only constraints has no columns. Its empty mapping
        // would otherwise match the entire (empty) ordinal range.
        if source.shape_width == 0 {
            refuse(" needs at least one mapped field.");
        } else if !source
            .fields
            .iter()
            .map(|(ordinal, _, _, _)| *ordinal)
            .eq(0..source.shape_width)
        {
            refuse(" must map every field of its shape once, in shape order.");
        }
        if !identifier_valid(&source.namespace, "postgres", false, true)
            || !identifier_valid(&source.name, "postgres", false, true)
        {
            refuse(" has a physical namespace or table name that PostgreSQL cannot represent.");
        }
        // bind_sources has already refused duplicate physical columns.
        let field_premises: Vec<_> = binding.premises.iter().filter(|p| {
            !matches!(p.key.as_str(), "read_only_object" | "row_domain_matches")
                && matches!(&p.scope, contract::PremiseScope::Source(scope) if Arc::ptr_eq(scope, owner))
        }).cloned().collect();
        for (_, field, compatible, value) in &source.fields {
            if !identifier_valid(&field.column, "postgres", false, false) {
                refuse(&format!(
                    " has a physical column for {} that PostgreSQL cannot represent.",
                    field.name
                ));
            }
            if !compatible {
                refuse(&format!(
                    " maps field {} to a PostgreSQL representation incompatible with its declaration.",
                    field.name
                ));
            }
            if !field_premises.is_empty()
                && !field_premise_problems(&field_premises, &contract::canonical_bytes(value))
                    .is_empty()
            {
                refuse(&format!(
                    " declares a premise inconsistent with the domain of field {}.",
                    field.name
                ));
            }
        }
        cube.sql = format!("{}.{}", quoted(&source.namespace), quoted(&source.name));
        cube.dimensions = source
            .fields
            .into_iter()
            .map(|(_, field, _, _)| Dimension {
                lineage: request
                    .lineage
                    .then(|| ColumnLineage::field(module, &cube.name, &field.name)),
                ..field
            })
            .collect();
        cubes.push(cube);
    }
    cubes
}

pub(super) fn forbidden(value: &PyStr) -> Option<String> {
    value
        .code_points()
        .find(|&p| control(p) || matches!(p, 0x7b | 0x7d | 0x5c | 0x60 | 0x24))
        .map(|p| format!("U+{p:04X}"))
}

fn reserved(name: &str, dimension: bool) -> bool {
    // Python hard keywords that pass snake_case, and names that Cube itself consumes.
    const KEYWORDS: &[&str] = &[
        "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
        "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is",
        "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with",
        "yield",
    ];
    KEYWORDS.contains(&name)
        || if dimension {
            matches!(name, "sql" | "sql_table" | "extends")
        } else {
            name == "constructor"
        }
}

impl Cube {
    fn phrase(&self) -> PyStr {
        let mut text = PyStr::from(format!("{} {} in ", self.kind, self.name));
        text.push_pystr(&self.module);
        text
    }

    fn premises(&self, model: &CubeModel) -> Vec<Premise> {
        Premise::merged(
            self.premises
                .iter()
                .flatten()
                .chain(model.reads().flat_map(|read| &read.premises)),
        )
    }

    fn refusals(&self, cubes: &[&Cube], model: Option<&CubeModel>, report: &mut Report) {
        let origin = if self.kind == "source" {
            INPUT
        } else {
            STATEMENT
        };
        let mut refuse = |rest: &str| {
            let mut text = self.phrase();
            text.push_str(rest);
            report.refuse(origin, &text);
        };
        for issue in &self.issues {
            refuse(issue);
        }
        if let Some(point) = self.request.as_ref().and_then(|r| r.refused(forbidden)) {
            refuse(&format!(
                ": request metadata contains {point}, which export-cube does not write."
            ));
        }
        if self.parameters {
            refuse(" reads query header parameters, which a Cube model cannot bind.");
        }
        if self.order.is_none() {
            refuse(
                " orders by a key that is not exactly one of its output columns, which a Cube model cannot name.",
            );
        }
        for field in &self.dimensions {
            match field.storage.as_deref() {
                None => refuse(&format!(
                    " has collect column {}, whose carrier only Pietto reassembles.",
                    field.name
                )),
                Some(kind) if dimension_type(kind).is_none() && self.issues.is_empty() => {
                    refuse(&format!(
                        " has column {} of storage {kind}, which export-cube does not qualify.",
                        field.name
                    ))
                }
                _ => {}
            }
        }
        let check = |what: &str, value: &PyStr| {
            forbidden(value).map(|point| {
                format!(": {what} contains {point}, which export-cube does not write.")
            })
        };
        for problem in [
            check("module path", &self.module),
            check("name", &PyStr::from(self.name.as_str())),
            check(
                if self.kind == "source" {
                    "sql_table"
                } else {
                    "SQL"
                },
                &PyStr::from(self.sql.as_str()),
            ),
        ]
        .into_iter()
        .flatten()
        {
            refuse(&problem);
        }
        for field in &self.dimensions {
            if let Some(problem) = check(
                &format!("dimension {}", field.name),
                &PyStr::from(field.column.as_str()),
            ) {
                refuse(&problem);
            }
        }
        let names = std::iter::once((self.name.as_str(), false)).chain(
            self.dimensions
                .iter()
                .map(|field| (field.name.as_str(), true)),
        );
        for (name, dimension) in names {
            let role = if dimension { "dimension" } else { "cube" };
            if !snake_case(name) {
                refuse(&format!(
                    " has {role} name {name}, which is not a lowercase snake-case name."
                ));
            } else if reserved(name, dimension) {
                refuse(&format!(" has reserved {role} name {name}."));
            }
            if dimension && self.name.len() + 2 + name.len() > ALIAS_BYTES {
                refuse(&format!(
                    " has alias {}__{name}, which is longer than 63 bytes.",
                    self.name
                ));
            }
        }
        let Some(model) = model else {
            refuse(NO_LINEAGE);
            return;
        };
        for line in lineage_module_refusals(
            &self.phrase(),
            &self.module,
            self.dimensions
                .iter()
                .filter_map(|field| field.lineage.as_ref())
                .chain(model.reads().flat_map(|read| &read.columns)),
            &self.premises(model),
            forbidden,
            "export-cube",
        ) {
            report.refuse(origin, &line);
        }
        let same = |other: &Cube| other.name == self.name;
        if let Some(mut line) = collision(cubes.iter().copied(), self, same, Cube::phrase) {
            line.push_str(&format!(" all become cube {}.", self.name));
            let input = cubes
                .iter()
                .any(|other| same(other) && other.kind == "source");
            report.refuse(if input { INPUT } else { STATEMENT }, &line);
        }
    }

    fn write(&self, yaml: &mut String, time_dimensions: bool, model: &CubeModel, lineage: bool) {
        let key = if self.kind == "source" {
            "sql_table"
        } else {
            "sql"
        };
        yaml.push_str(&format!(
            "  - name: {}\n    {key}: {}\n",
            quote(&self.name),
            quote(&self.sql)
        ));
        if let Some(text) = &self.description {
            yaml.push_str(&format!("    description: {}\n", quote(text)));
        }
        yaml.push_str("    meta:\n      pietto:\n");
        yaml.push_str(&format!(
            "        module: {}\n        kind: {}\n        name: {}\n",
            quote(self.module.as_str().expect("surrogates refused")),
            quote(&self.kind),
            quote(&self.name)
        ));
        if let Some(request) = &self.request {
            request.write(yaml, 8);
        }
        let order = self.order.as_deref().expect("unmapped orders refused");
        yaml.push_str(if order.is_empty() {
            "        order_by: []\n"
        } else {
            "        order_by:\n"
        });
        for (label, direction, nulls) in order {
            yaml.push_str(&format!(
                "          - column: {}\n            direction: {}\n            nulls: {}\n",
                quote(label),
                quote(direction),
                quote(nulls.value())
            ));
        }
        if let Some(found) = &self.grouping_sets {
            write_grouping_sets(found, yaml, 8, quote);
        }
        if lineage {
            let premises = self.premises(model);
            if self.premises.is_some() || !premises.is_empty() {
                write_premises(&premises, yaml, 8, quote);
            }
        }
        if let Some(omitted) = &model.omitted {
            write_omitted(&self.name, omitted, yaml);
        }
        if !model.joins.is_empty() {
            yaml.push_str("    joins:\n");
        }
        for join in &model.joins {
            yaml.push_str(&format!(
                "      - name: {}\n        sql: {}\n        relationship: {}\n",
                quote(&join.cube),
                quote(&join.sql),
                quote(join.relationship)
            ));
        }
        yaml.push_str(if self.dimensions.is_empty() {
            "    dimensions: []\n"
        } else {
            "    dimensions:\n"
        });
        for field in &self.dimensions {
            // A fixed report presents exact numeric values as text, including integers
            // outside the exact range of a JavaScript Number.
            let exact = self.request.is_some()
                && matches!(field.storage.as_deref(), Some("pg_numeric" | "pg_int8"));
            let kind = match field.storage.as_deref() {
                _ if exact => "string",
                Some("pg_date" | "pg_timestamp" | "pg_timestamptz") if time_dimensions => "time",
                storage => storage
                    .and_then(dimension_type)
                    .expect("unmapped storage refused"),
            };
            let mut sql = format!("{{CUBE}}.{}", quoted(&field.column));
            if field
                .storage
                .as_deref()
                .and_then(sqlite::logical_type)
                .is_some()
            {
                sql = format!("CAST({sql} AS TEXT) COLLATE BINARY");
            } else if exact || matches!(field.storage.as_deref(), Some("pg_char" | "pg_enum")) {
                // The same read as in Pietto's own SQL: text without the padding of `char(n)`, and
                // the label of an `enum`.
                sql = format!("CAST({sql} AS pg_catalog.text)");
            }
            yaml.push_str(&format!(
                "      - name: {}\n        sql: {}\n        type: {}\n",
                quote(&field.name),
                quote(&model.display(sql, field.storage.as_deref())),
                quote(kind)
            ));
            if model.keys.contains(&field.name) {
                // Cube hides a key that does not say that it is public.
                yaml.push_str("        primary_key: true\n        public: true\n");
            }
            if let Some(lineage) = &field.lineage {
                lineage.write(yaml, 8, quote);
            }
        }
        for dimension in &model.dimensions {
            write_member(dimension, yaml, model, lineage);
        }
        if !model.measures.is_empty() {
            yaml.push_str("    measures:\n");
        }
        for measure in &model.measures {
            write_member(measure, yaml, model, lineage);
        }
    }
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn write_omitted(root: &str, omitted: &[(String, String)], yaml: &mut String) {
    let empty = if omitted.is_empty() { " []" } else { "" };
    yaml.push_str(&format!("        omitted:{empty}\n"));
    for (name, reason) in omitted {
        yaml.push_str(&omission(root, name, reason));
    }
}

pub(super) fn omission(root: &str, name: &str, reason: &str) -> String {
    format!(
        "          - name: {}\n            reason: {}\n",
        if short(name) {
            quote(&format!("{root}.{name}"))
        } else {
            quote(name)
        },
        quote(reason)
    )
}

fn write_member(member: &Member, yaml: &mut String, model: &CubeModel, lineage: bool) {
    yaml.push_str(&format!("      - name: {}\n", quote(&member.name)));
    if let Some(sql) = &member.sql {
        yaml.push_str(&format!("        sql: {}\n", quote(sql)));
    }
    yaml.push_str(&format!("        type: {}\n", quote(member.kind)));
    if let Some(filter) = &member.filter {
        yaml.push_str(&format!(
            "        filters:\n          - sql: {}\n",
            quote(filter)
        ));
    }
    if member.hidden {
        yaml.push_str("        public: false\n");
    } else if lineage
        && let Some(column) = model
            .lineage
            .get(&member.name)
            .and_then(|read| read.columns.first())
    {
        column.write(yaml, 8, quote);
    }
}

fn write_view(view: &View, yaml: &mut String) {
    yaml.push_str(&format!(
        "  - name: {}\n    meta:\n      pietto:\n        module: {}\n        model: {}\n",
        quote(&view.name),
        quote(&view.module),
        quote(&view.model)
    ));
    write_omitted(&view.model, &view.omitted, yaml);
    yaml.push_str("    cubes:\n");
    for cube in &view.cubes {
        yaml.push_str(&format!("      - join_path: {}\n", quote(&cube.join_path)));
        if let Some(prefix) = &cube.prefix {
            yaml.push_str(&format!(
                "        prefix: true\n        alias: {}\n",
                quote(prefix)
            ));
        }
        let names = match &cube.members {
            Includes::Only(names) => {
                yaml.push_str("        includes:\n");
                names
            }
            Includes::AllExcept(excluded) => {
                yaml.push_str("        includes: '*'\n");
                if !excluded.is_empty() {
                    yaml.push_str("        excludes:\n");
                }
                excluded
            }
        };
        for member in names {
            yaml.push_str(&format!("          - {}\n", quote(member)));
        }
    }
}

/// What the models add to `cubes`, by their places, and their views.
fn with_models(
    context: &_EmissionContext,
    cubes: &[&Cube],
    request: &ExportRequest<'_>,
) -> Result<(Vec<CubeModel>, Vec<View>), &'static str> {
    if request.report.is_some() {
        return Ok((
            cubes.iter().map(|_| CubeModel::default()).collect(),
            Vec::new(),
        ));
    }
    let facts: Vec<CubeFacts<'_>> = (cubes.iter())
        .map(|cube| CubeFacts {
            module: &cube.module,
            name: &cube.name,
            source: cube.kind == "source",
            dimensions: (cube.dimensions.iter())
                .map(|field| (field.name.as_str(), field.column.as_str()))
                .collect(),
        })
        .collect();
    let refused = |text: &str| forbidden(&PyStr::from(text));
    let named = |cube: &str, name: &str| {
        if !snake_case(name) {
            Some("its name is not a lowercase snake-case name".to_owned())
        } else if reserved(name, true) {
            Some("its name is reserved".to_owned())
        } else if cube.len() + 2 + name.len() > ALIAS_BYTES {
            Some(format!(
                "the alias {cube}__{name} is longer than {ALIAS_BYTES} bytes"
            ))
        } else {
            None
        }
    };
    let kind = |storage: &str| match storage {
        "pg_date" | "pg_timestamp" | "pg_timestamptz" if request.time_dimensions => Some("time"),
        storage => dimension_type(storage),
    };
    cube_models(context, &facts, &refused, &named, &kind, request.lineage)
}

/// Validate the entire selection before creating any stdout bytes.
pub fn run_export_cube(request: &ExportRequest<'_>, _python: Version) -> Arc<ProjectEmitResult> {
    let mut report = Report::new("cube");
    if request.sqlite {
        let Some((context, cube)) = sqlite::report(request, &mut report) else {
            return report.result(Vec::new());
        };
        return render(&context, request, report, &[], &[Ok(cube)]);
    }
    let Some((context, selected)) = select(
        request.project,
        request.contract,
        request.settings,
        request.report.as_ref(),
        (request.module, request.kind, request.name),
        None,
        &mut report,
    ) else {
        return report.result(Vec::new());
    };
    let sources = if request.report.is_none() && request.kind.is_none_or(|kind| kind == "source") {
        sources(&context, request, &mut report)
    } else {
        Vec::new()
    };
    if report.exit == 0 && sources.is_empty() && selected.is_empty() {
        unmatched(&mut report, &context, request.module);
    }
    // Contract-origin refusals precede statement outcomes. Each refused
    // statement keeps its place among its neighbours, including BLOCKED ones.
    let statements: Vec<_> = selected
        .into_iter()
        .map(|selected| statement(&context, selected, request.lineage))
        .collect();
    render(&context, request, report, &sources, &statements)
}

fn render(
    context: &_EmissionContext,
    request: &ExportRequest<'_>,
    mut report: Report,
    sources: &[Cube],
    statements: &[Result<Cube, (String, String)>],
) -> Arc<ProjectEmitResult> {
    let outcomes = sources
        .iter()
        .map(Ok)
        .chain(statements.iter().map(Result::as_ref));
    let cubes: Vec<_> = outcomes.clone().filter_map(Result::ok).collect();
    let (models, views) = match with_models(context, &cubes, request) {
        Ok(models) => models,
        Err(message) => {
            report.refuse("batch_output_limit", &PyStr::from(message));
            return report.result(Vec::new());
        }
    };
    // One model per cube in refusal order. Failed statements have no cube.
    let mut additions = models.iter();
    for outcome in outcomes {
        match outcome {
            Ok(cube) => cube.refusals(&cubes, additions.next(), &mut report),
            Err((status, text)) => report.failed(status, text),
        }
    }
    let mut stdout = String::new();
    if report.exit == 0 {
        let mut ordered: Vec<_> = cubes.into_iter().zip(&models).collect();
        ordered.sort_by_key(|(cube, _)| cube.position);
        stdout.push_str("cubes:\n");
        for (cube, model) in ordered {
            cube.write(&mut stdout, request.time_dimensions, model, request.lineage);
        }
        if !views.is_empty() {
            stdout.push_str("views:\n");
        }
        for view in &views {
            write_view(view, &mut stdout);
        }
    }
    report.result(stdout.into_bytes())
}
