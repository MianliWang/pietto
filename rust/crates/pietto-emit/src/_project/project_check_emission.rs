//! The data rules of a project as SQL (`emit-sql --project --kind check`): for each rule a
//! statement that counts its violations in one row and column, `violations`, and one that selects
//! the violating rows.
//!
//! The project emits only tables and queries, so the rules are read in a second analysis of the
//! same opened modules ([`with_scripts`]) that adds queries to them:
//! - for a rule without a fixed shape, the query of its violating rows and the query that counts
//!   them (`data_rules`), which the target's emitter writes and verifies as any other query;
//! - for a rule with a fixed shape (`not_null`, `unique`, `domain`, and a `references` check over
//!   two sources), a query that reads the fields of its sources. Its verified emission is the
//!   authority for their tables, columns and representations; the statements themselves are written
//!   here and read back by `project_check_verification`.
//!
//! A fixed shape relies on no premise about the rows, so it needs none ([`with_rows_promised`]): it
//! tests NULL itself, and compares Text by code point and a MySQL Float by value whatever the
//! column's collation ([`key_term`]).
//!
//! No rule states the collation that the contract declares of a column, so the checks that a table
//! or query relies on end with one of its own for each ([`collation_statements`]).
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Definition, FieldDef, Id, NodeId, RelationshipTemplate, ShapeDef, SourceDef, Span,
    TypeExpr,
};
use pietto_diag::errors::{Diagnostic, Severity};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLPlan, ProjectSQLSourceBinding, check_analysis_bundle, planned_relations,
    statement_diagnostics,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable;
use pietto_project::_project::check::RuleInputs;
use pietto_project_base::_project::project_verification_scope::{entry, item};
use pietto_project_core::_project::model::{ProjectRowField, ProjectRowFieldNullability};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::module_catalog::occ_def_raw;
use pietto_project_core::_project::module_package_compilation::_dependency_package;
use pietto_project_core::_project::module_relation_resolution::{
    ProjectModuleRelationResolutionEnvironment, ProjectResolvedModuleRelationSymbol,
};
use pietto_project_core::_project::module_resolution::ProjectResolvedModuleTypeReference;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_semantic::semantic::data_rules::{
    BATCH_NODES, CheckForm, Coverage, DataRule, NamedType, RuleFacts, RuleKind, Violations,
    data_rules, relationship, row_query, violation_queries,
};
use pietto_semantic::semantic::decimal_types::DecimalType;
use pietto_semantic::semantic::model_members::HiddenModels;
use pietto_semantic::semantic::premises::PremiseRole;
use pietto_sql::sql::mysql_pairs::{Operand, quiet_casts};
use pietto_sql::sql::mysql_render::{_render_text_literal, DATE_IS_NULL, MYSQL_GROUPS, MYSQL_HINT};
use pietto_sql::sql::render::ONE_ZERO;
use pietto_sql::sql::sqlite_calendar::{time_micros, time_text};
use pyvalue::PyStr;
use pyvalue::json::Value;

use crate::_project::project_catalog_storage::sqlite_class;
use crate::_project::project_check_verification;
use crate::_project::project_duckdb_emission::_Values;
use crate::_project::project_duckdb_sql;
use crate::_project::project_premise_proof::{MYSQL_COLLATIONS_SQL, POSTGRES_COLLATIONS_SQL};
use crate::_project::project_premises::{Premise as DataPremise, outcome_premises};
use crate::_project::project_scalar_meaning::{MAX_TIMESTAMP_TICKS, MIN_TIMESTAMP_TICKS};
use crate::_project::project_sql_emission::{EmissionOutcome, diagnostic_value, object};
use crate::_project::project_sql_emission_cli::{
    _EmissionContext, _emission_failure, _emit_owner_at, _normalized_failure, _unnamed_path, _utf8,
    DEFAULT_RULES, EMIT_OWNER_FRAMES, listed, owner_name, serialize_emission, status, with_scripts,
};
use crate::_project::project_sql_emission_contract::{
    Blocker, BlockerSubject, BoundSource, Premise, ResourceLimits, canonical, get_member, is_str,
    read_contract, retained_json, str_of, with_member,
};
use crate::_project::project_sql_emission_rows::narrow_int;
use crate::_project::project_sqlite_decimals::{Storage, power};
use crate::_project::project_sqlite_emission::{EPOCH, declared_units};
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

/// The format of a rule's document, as the single-file emission's (`docs/spec/cli-json-v1.md`).
pub(super) const FORMAT: &str = "pietto.check-emission.v1";
/// The kind that selects data rules, beside `table` and `query`.
pub(super) const KIND: &str = "check";
/// The kind of the check of a collation that the contract declares.
pub(super) const COLLATION: &str = "collation";
const VERIFIED: &str = "VERIFIED";
/// The premise of a source whose rows are all in their fields' domains.
const ROW_DOMAIN: &str = "row_domain_matches";
/// The PIE-B1003 detail of a rule whose condition the target has no fixed statement for.
const NOT_ADMITTED: &str = "check_condition_not_admitted";
/// The PIE-B1008 detail of a fixed statement that the verifier refused.
const SHAPE_MISMATCH: &str = "internal_check_shape_mismatch";

/// A data rule and the module that declares it.
pub(super) struct ProjectRule {
    pub module: PyStr,
    position: usize,
    /// Whether the module belongs to a dependency package.
    pub dependency: bool,
    pub rule: DataRule,
    /// The module and the name of the source whose rows the rule is about, where it is a source.
    pub source: Option<(PyStr, String)>,
}

/// The rules of every module of `context`, in module order and in each module in the order of
/// `data_rules`.
pub(super) fn catalog(context: &_EmissionContext) -> Vec<ProjectRule> {
    let Some(inputs) = &context.rules else {
        return Vec::new();
    };
    let facts = ProjectFacts::new(context);
    let mut rules = Vec::new();
    for (position, module) in context.modules.iter().enumerate() {
        let (Some(input), Some(parsed)) = (&module.parsed_input, inputs.parsed(&module.path))
        else {
            continue;
        };
        let compilation = context.package_compilation.as_deref();
        let dependency = _dependency_package(compilation, &module.path).is_some();
        let module_facts = facts.module(context, inputs, position);
        for rule in data_rules(&context.ast, input.script, &module_facts, parsed) {
            let source = module_facts.source(&context.ast, &rule.subject);
            rules.push(ProjectRule {
                module: module.path.clone(),
                position,
                dependency,
                rule,
                source,
            });
        }
    }
    rules
}

/// A rule over one field of `table`, for the query that an attempt opens with ([`Carrier`]).
pub(super) fn opening(context: &_EmissionContext, table: &Table) -> Option<ProjectRule> {
    let mut modules = context.modules.iter();
    let position = modules.position(|module| module.path == table.module)?;
    let script = context.modules[position].parsed_input.as_ref()?.script;
    let mut definitions = context.ast.get(script).definitions.iter();
    let declaration = definitions.find_map(|definition| match definition {
        Definition::SourceDef(id) if context.ast.get(*id).name == table.source => Some(id.raw()),
        _ => None,
    })?;
    Some(ProjectRule {
        module: table.module.clone(),
        position,
        dependency: false,
        rule: DataRule {
            kind: RuleKind::Unique,
            name: table.source.clone(),
            subject: table.source.clone(),
            fields: vec![table.columns.first()?.name.clone()],
            form: None,
            coverage: None,
            declaration,
        },
        source: Some((table.module.clone(), table.source.clone())),
    })
}

/// The rule set for the statements of data rules: `v2` has none for them, and what a statement
/// relies on is the same in its authored form.
fn rules_of_checks(rewrite_rules: &str) -> &str {
    if rewrite_rules == DEFAULT_RULES {
        "off"
    } else {
        rewrite_rules
    }
}

/// The status and the document of what the statement of the table or query `owner` relies on: the
/// rules of `rules`, then the collations; where it has no statement, its own refusal.
pub(super) fn relied(
    context: &_EmissionContext,
    owner: &Arc<ProjectDeclarationOccurrence>,
    rules: &[ProjectRule],
    dialect: &str,
    policy: ProjectSQLLiteralPolicy,
    rewrite_rules: &str,
) -> (String, Vec<u8>) {
    let ast = &*context.ast;
    let frames = EMIT_OWNER_FRAMES;
    let outcome = _emit_owner_at(
        frames,
        context,
        owner,
        dialect,
        policy,
        rules_of_checks(rewrite_rules),
        false,
    );
    let Some(premises) = outcome_premises(ast, &outcome) else {
        return (status(&outcome).to_owned(), serialize_emission(&outcome));
    };
    let (mut selected, mut roles) = (Vec::new(), Vec::new());
    let mut collations = Vec::new();
    let mut unstated = true;
    if let Ok((plan, premises)) = &premises {
        for rule in rules {
            let fact = plan
                .sources
                .iter()
                .zip(premises)
                .find_map(|(source, facts)| {
                    (source.module.path == rule.module
                        && ast.get(source.declaration).name == rule.rule.subject)
                        .then(|| facts.iter().find(|fact| rule.states(&fact.subject)))
                        .flatten()
                });
            if let Some(fact) = fact {
                selected.push(rule);
                roles.push(&fact.roles[..]);
            }
        }
        for (source, facts) in plan.sources.iter().zip(premises) {
            for fact in facts {
                if let DataPremise::Collation(port) = &fact.subject {
                    let name = &ast.get(source.declaration).name;
                    let field = port.identity.name.as_str();
                    collations.push((&source.module.path, name, field, &fact.roles[..]));
                }
            }
        }
        unstated =
            selected.len() + collations.len() != premises.iter().map(Vec::len).sum::<usize>();
    }
    let checks = Checks::new(context, selected, dialect, rewrite_rules);
    let read = planned_relations(ast, &context.bundle, owner).unwrap_or_default();
    checks.answer(&read, || {
        let declaration = occ_def_raw(&owner.definition);
        let lost = || checks.blocked_at(declaration, "PIE-B1008", SHAPE_MISMATCH);
        if unstated {
            return Err(lost());
        }
        let mut found = (roles.iter().enumerate())
            .map(|(at, roles)| checks.check(at, roles))
            .collect::<Emitted<Vec<_>>>()?;
        if !collations.is_empty() {
            let tables = contract_tables(&context.contract_bytes);
            if let Outcome::EmissionOutcome(outcome) = &outcome {
                let artifact = outcome.artifact.as_ref().and_then(|found| found.base());
                let premises = artifact.map_or(&[][..], |found| &found.request.premises);
                checks.environment(declaration, premises)?;
            }
            for (module, name, field, roles) in &collations {
                let table = (tables.iter())
                    .find(|table| table.module == **module && table.source == **name);
                let check = table.and_then(|table| collation_check(dialect, table, field, roles));
                found.push(check.ok_or_else(lost)?);
            }
        }
        let module = &context.modules[usize::try_from(owner.module_position).unwrap_or(usize::MAX)];
        checks.document(
            &read,
            owner_value(
                &module.path,
                owner.identity.declaration_kind.value(),
                owner_name(ast, owner),
            ),
            found,
        )
    })
}

/// The statement that selects the violating rows of each of `rules`, or the rule's refusal.
pub(super) fn rows_statements(
    context: &_EmissionContext,
    rules: Vec<&ProjectRule>,
    dialect: &str,
) -> Vec<Emitted<Statement>> {
    // One verification scope: each rule's item starts from the marks of its batch.
    entry(|| {
        let count = rules.len();
        let checks = Checks::new(context, rules, dialect, "off");
        let rows = |at| match checks.statements(at) {
            Ok((_, rows)) => Ok(rows),
            Err(refused) => Err(checks.refusal(&checks.reads_of(at), &refused)),
        };
        (0..count).map(|at| item(|| rows(at))).collect()
    })
}

fn owner_value(module: &PyStr, kind: &str, name: &str) -> Value {
    object(vec![
        ("module", Value::Str(module.clone())),
        ("kind", string(kind)),
        ("name", string(name)),
    ])
}

impl ProjectRule {
    /// Whether this rule of a source states `premise`, a fact of the same source.
    fn states(&self, premise: &DataPremise) -> bool {
        match premise {
            DataPremise::NonNull(port) => {
                self.rule.kind == RuleKind::NotNull
                    && self.rule.fields == [port.identity.name.as_str()]
            }
            DataPremise::Unique(key) => {
                self.rule.kind == RuleKind::Unique && self.rule.declaration == key.raw()
            }
            // `relied` writes its check.
            DataPremise::Collation(_) => false,
        }
    }
}

/// What the rules of a project read of its analysis, by the nodes of its modules.
struct ProjectFacts {
    shapes: HashMap<Id<SourceDef>, Id<ShapeDef>>,
    types: HashMap<Id<TypeExpr>, Arc<ProjectResolvedModuleTypeReference>>,
    /// The fields of each source, table and query.
    rows: HashMap<NodeId, Vec<Arc<ProjectRowField>>>,
    /// The fields whose contract domain is narrower than their storage, each a module, a source
    /// and a field; `None` where the contract cannot be read, whose refusal a rule then gives.
    domains: Option<Vec<(PyStr, String, String)>>,
}

impl ProjectFacts {
    fn new(context: &_EmissionContext) -> Self {
        let semantic = &context.completed.semantic_result;
        let (mut shapes, mut types) = (HashMap::new(), HashMap::new());
        let resolutions = &semantic.module_type_source_resolutions;
        for environment in resolutions.iter().flat_map(|found| &found.environments) {
            for found in &environment.source_shape_resolutions {
                if let OccDef::Definition(Definition::ShapeDef(shape)) =
                    found.target_symbol.target_occurrence.definition
                {
                    shapes.insert(found.reference.source, shape);
                }
            }
            for found in &environment.type_resolutions {
                types.insert(found.reference.type_expr, found.clone());
            }
        }
        let rows = (context.bundle.verification.root.entries.iter())
            .filter_map(|entry| {
                let fields = entry.output()?.field_evidence();
                Some((occ_def_raw(&entry.owner().definition), fields))
            })
            .collect();
        Self {
            shapes,
            types,
            rows,
            domains: narrowed_fields(&context.contract_bytes),
        }
    }

    fn module<'a>(
        &'a self,
        context: &'a _EmissionContext,
        inputs: &'a RuleInputs,
        position: usize,
    ) -> ModuleFacts<'a> {
        let module = &context.modules[position];
        let resolutions = &context
            .completed
            .semantic_result
            .module_relation_resolutions;
        let relations = (resolutions.iter())
            .flat_map(|found| found.find_module_path(&module.path))
            .next();
        ModuleFacts {
            project: self,
            inputs,
            path: &module.path,
            imported: (module.parsed_input.as_ref())
                .map_or(&[], |input| input.imported_relationships.as_slice()),
            relations,
        }
    }
}

/// The facts of the rules of one module.
struct ModuleFacts<'a> {
    project: &'a ProjectFacts,
    inputs: &'a RuleInputs,
    path: &'a PyStr,
    imported: &'a [(String, PyStr, String)],
    relations: Option<Arc<ProjectModuleRelationResolutionEnvironment>>,
}

impl ModuleFacts<'_> {
    /// The source, table or query that the module names `name`, its own or an imported one.
    fn relation(&self, name: &str) -> Option<Arc<ProjectResolvedModuleRelationSymbol>> {
        let found = self.relations.as_ref()?.find_relation_name(name);
        let [symbol] = found.as_slice() else {
            return None;
        };
        Some(symbol.clone())
    }

    /// The module and the name of the source that the module names `name`.
    fn source(&self, ast: &Ast, name: &str) -> Option<(PyStr, String)> {
        let found = self.relation(name)?;
        let OccDef::Definition(Definition::SourceDef(source)) = found.target_occurrence.definition
        else {
            return None;
        };
        let module = found.target_identity.module_path.clone();
        Some((module, ast.get(source).name.clone()))
    }

    fn row(&self, name: &str) -> &[Arc<ProjectRowField>] {
        let found = self.relation(name);
        let row = found.and_then(|found| {
            (self.project.rows).get(&occ_def_raw(&found.target_occurrence.definition))
        });
        row.map_or(&[], Vec::as_slice)
    }

    /// The type of `field` of the source that the module names `source`.
    fn type_of(
        &self,
        ast: &Ast,
        (source, field): (&str, &str),
    ) -> Option<&ProjectResolvedModuleTypeReference> {
        self.source(ast, source)?;
        let field = self.row(source).iter().find(|found| found.name == field)?;
        let type_expr = ast.get(field.field_def?).type_expr;
        self.project.types.get(&type_expr).map(|found| &**found)
    }
}

impl RuleFacts for ModuleFacts<'_> {
    fn models(&self, _ast: &Ast) -> Option<(Arc<HiddenModels>, usize)> {
        self.inputs.models(self.path)
    }

    fn shape(&self, _ast: &Ast, source: Id<SourceDef>) -> Option<Id<ShapeDef>> {
        self.project.shapes.get(&source).copied()
    }

    fn non_null(&self, _ast: &Ast, source: Id<SourceDef>, field: Id<FieldDef>) -> bool {
        let fields = self.project.rows.get(&source.raw());
        fields.into_iter().flatten().any(|found| {
            found.field_def == Some(field)
                && found.nullability == ProjectRowFieldNullability::NonNull
        })
    }

    fn named_type(&self, _ast: &Ast, type_expr: Id<TypeExpr>) -> Option<NamedType> {
        let symbol = self.project.types.get(&type_expr)?.direct_symbol.as_ref()?;
        match symbol.target_occurrence.definition {
            OccDef::Definition(Definition::TypeDef(alias)) => Some(NamedType::Alias(alias)),
            OccDef::Definition(Definition::EnumDef(labels)) => Some(NamedType::Enum(labels)),
            _ => None,
        }
    }

    fn fields(&self, name: &str) -> Vec<String> {
        self.row(name)
            .iter()
            .filter(|field| field.resolved_type.nested.is_none())
            .map(|field| field.name.clone())
            .collect()
    }

    fn same_type(&self, ast: &Ast, one: (&str, &str), other: (&str, &str)) -> bool {
        let (Some(one), Some(other)) = (self.type_of(ast, one), self.type_of(ast, other)) else {
            return false;
        };
        one.canonical_kind == other.canonical_kind
            && one.canonical_name == other.canonical_name
            && one.canonical_target_identity == other.canonical_target_identity
    }

    fn source_of(&self, name: &str) -> Option<Id<SourceDef>> {
        match self.relation(name)?.target_occurrence.definition {
            OccDef::Definition(Definition::SourceDef(source)) => Some(source),
            _ => None,
        }
    }

    fn relationship(&self, ast: &Ast, name: &str) -> Option<Id<RelationshipTemplate>> {
        let own = self.inputs.parsed(self.path);
        if let Some(found) = own.and_then(|script| relationship(ast, script, name)) {
            return Some(found);
        }
        let (_, path, name) = self.imported.iter().find(|(local, ..)| local == name)?;
        relationship(ast, self.inputs.parsed(path)?, name)
    }

    fn has_domain(&self, ast: &Ast, source: Id<SourceDef>, field: &str) -> bool {
        self.project.domains.as_ref().is_none_or(|narrowed| {
            narrowed.iter().any(|(module, name, narrow)| {
                module == self.path && *name == ast.get(source).name && narrow == field
            })
        })
    }
}

/// The sources that the contract `data` describes; none where it cannot be read.
pub(super) fn contract_tables(data: &[u8]) -> Vec<Table> {
    let Ok((document, _)) = read_contract(data) else {
        return Vec::new();
    };
    (list(&document, "sources").iter())
        .filter_map(Table::of)
        .collect()
}

/// The fields of the contract `data` whose domain is narrower than what their column can hold.
fn narrowed_fields(data: &[u8]) -> Option<Vec<(PyStr, String, String)>> {
    read_contract(data).ok()?;
    let mut narrowed = Vec::new();
    for table in contract_tables(data) {
        for column in &table.columns {
            if column.domain("f") != Domain::Enforced {
                narrowed.push((
                    table.module.clone(),
                    table.source.clone(),
                    column.name.clone(),
                ));
            }
        }
    }
    Some(narrowed)
}

/// The contract `data` where each source promises that its rows are in their fields' domains
/// (`row_domain_matches`): the fixed statements test this promise, so the queries that read their
/// sources do not ask for it. A contract that cannot be read is refused as for any other query.
fn with_rows_promised(data: &Arc<Vec<u8>>) -> Arc<Vec<u8>> {
    let promised = |source: &Value| {
        let Some(Value::Array(premises)) = get_member(source, "premises") else {
            return source.clone();
        };
        let mut premises = premises.clone();
        let promises =
            |premise: &Value| get_member(premise, "key").is_some_and(|key| is_str(key, ROW_DOMAIN));
        let mut found = premises.iter_mut().filter(|premise| promises(premise));
        match (found.next(), found.next()) {
            (None, _) => premises.push(object(vec![
                ("key", string(ROW_DOMAIN)),
                ("scope", string("source")),
                ("value", Value::Bool(true)),
            ])),
            (Some(premise), None)
                if matches!(get_member(premise, "value"), Some(Value::Bool(false))) =>
            {
                *premise = with_member(premise, "value", Value::Bool(true));
            }
            _ => {}
        }
        with_member(source, "premises", Value::Array(premises))
    };
    let Ok((document, _)) = read_contract(data) else {
        return data.clone();
    };
    let Some(Value::Array(sources)) = get_member(&document, "sources") else {
        return data.clone();
    };
    let sources = Value::Array(sources.iter().map(promised).collect());
    canonical(&with_member(&document, "sources", sources)).map_or_else(|_| data.clone(), Arc::new)
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    match get_member(value, key) {
        Some(Value::Array(items)) => items,
        _ => &[],
    }
}

/// A source as the contract describes it.
pub struct Table {
    pub module: PyStr,
    pub source: String,
    pub namespace: String,
    pub name: String,
    pub columns: Vec<Column>,
}

/// A field of a source, its column, and the storage and the domain of its values.
pub struct Column {
    pub name: String,
    pub column: String,
    pub representation: Value,
}

impl Table {
    fn of(source: &Value) -> Option<Self> {
        let text = |value: &Value, key: &str| Some(str_of(get_member(value, key)?)?.to_owned());
        let relation = get_member(source, "relation")?;
        let columns = list(source, "fields").iter().map(|field| {
            Some(Column {
                name: text(field, "name")?,
                column: text(field, "column")?,
                representation: get_member(field, "representation")?.clone(),
            })
        });
        Self::new(
            get_member(source, "selector")?,
            &text(relation, "namespace")?,
            &text(relation, "name")?,
            columns.collect::<Option<_>>()?,
        )
    }

    fn new(selector: &Value, namespace: &str, name: &str, columns: Vec<Column>) -> Option<Self> {
        let text = |key: &str| str_of(get_member(selector, key)?);
        Some(Self {
            module: PyStr::from(text("module")?),
            source: text("name")?.to_owned(),
            namespace: namespace.to_owned(),
            name: name.to_owned(),
            columns,
        })
    }

    /// `{module, name, relation}` of the source, as the document lists the sources of a rule.
    fn value(&self) -> Value {
        object(vec![
            ("module", Value::Str(self.module.clone())),
            ("name", string(&self.source)),
            ("relation", self.relation()),
        ])
    }

    fn relation(&self) -> Value {
        object(vec![
            ("namespace", string(&self.namespace)),
            ("name", string(&self.name)),
        ])
    }
}

fn string(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

/// How a target tests that a value lies in its field's contract domain.
#[derive(Debug, PartialEq)]
enum Domain {
    /// The storage holds no other value.
    Enforced,
    /// This condition is true for a value outside the domain, and false for one in it.
    Outside(String),
    /// The target has no such test.
    NotAdmitted,
}

/// The most bytes that a value of a text storage takes, and so the most characters it has: a
/// PostgreSQL value is below 1 GiB, and an Arrow string of the DuckDB route has 32-bit offsets. A
/// drafted contract states these numbers.
fn longest(kind: &str) -> Option<i128> {
    match kind {
        "pg_text" | "pg_varchar" => Some((1 << 30) - 1),
        "arrow_string" => Some(i32::MAX.into()),
        _ => None,
    }
}

/// The number that an integer storage starts and ends with.
fn whole(kind: &str) -> Option<(i128, i128)> {
    Some(match kind {
        "pg_int2" | "my_smallint" => (i16::MIN.into(), i16::MAX.into()),
        "pg_int4" | "my_int" => (i32::MIN.into(), i32::MAX.into()),
        "pg_int8" | "my_bigint" | "arrow_int64" | "sqlite_integer" => {
            (i64::MIN.into(), i64::MAX.into())
        }
        // Wider than the greatest Int.
        "my_ubigint" => (0, u64::MAX.into()),
        _ => {
            let (least, most) = narrow_int(kind)?.1;
            (least.into(), most.into())
        }
    })
}

const FIRST_DATE: &str = "1000-01-01";
const LAST_DATE: &str = "9999-12-31";
const FIRST_TIMESTAMP: &str = "1000-01-01 00:00:00";
const LAST_TIMESTAMP: &str = "9999-12-31 23:59:59.499999";

/// The test of a SQLite text that spells no time of the civil range with six decimal places.
fn civil_text(f: &str) -> String {
    // DATETIME takes the hour 24 and gives it back.
    format!(
        "SUBSTR({f}, 1, 19) IS NOT DATETIME(SUBSTR({f}, 1, 19)) COLLATE BINARY \
         OR SUBSTR({f}, 12, 2) > '23' \
         OR SUBSTR({f}, 20) NOT GLOB '.[0-9][0-9][0-9][0-9][0-9][0-9]' \
         OR INSTR({f}, CHAR(0)) > 0 \
         OR {f} < '{FIRST_DATE}' COLLATE BINARY \
         OR {f} > '{LAST_TIMESTAMP}' COLLATE BINARY"
    )
}

/// The test of a MySQL date that no calendar has: MySQL can store the month 0, for which
/// `LAST_DAY` gives a warning, the day 0, and a day that its month lacks.
fn no_calendar_day(f: &str) -> String {
    format!(
        "CASE WHEN MONTH({f}) = 0 OR DAYOFMONTH({f}) = 0 THEN TRUE \
         ELSE DAYOFMONTH({f}) > DAYOFMONTH(LAST_DAY({f})) END"
    )
}

impl Column {
    /// The storage kind that the contract gives the column.
    #[must_use]
    pub fn storage(&self) -> Option<&str> {
        str_of(get_member(
            get_member(&self.representation, "storage")?,
            "kind",
        )?)
    }

    /// The logical type that the column's domain names.
    #[must_use]
    pub fn logical_type(&self) -> Option<&'static str> {
        Some(match self.text("domain", "kind") {
            "int_range" => "Int",
            "bool01" => "Bool",
            "finite_float" => "Float",
            "text" => "Text",
            "decimal" => "Decimal",
            "date" => "Date",
            "timestamp" => "Timestamp",
            "instant" => "Instant",
            "uuid" => "UUID",
            "bytes" => "Bytes",
            "json" => "Json",
            // The statements read a label as a text.
            "enum" => "Text",
            _ => return None,
        })
    }

    /// The precision and the scale of a `Decimal` column.
    #[must_use]
    pub fn digits(&self) -> Option<(i64, i64)> {
        let digits = |key| i64::try_from(self.number("domain", key)?).ok();
        digits("precision").zip(digits("scale"))
    }

    /// The storage of a MySQL column of a time, and the decimal places of its seconds.
    fn time_storage(&self) -> Option<(&str, i128)> {
        let kind = self.storage()?;
        let places = self.number("storage", "fractional_seconds")?;
        matches!(kind, "my_datetime" | "my_timestamp").then_some((kind, places))
    }

    /// How a SQLite file keeps a `Decimal` column, and its scale.
    fn kept_units(&self) -> Option<(Storage, u32)> {
        let storage = Storage::of(self.storage()?)?;
        Some((storage, u32::try_from(self.digits()?.1).ok()?))
    }

    /// The text of `key` of the storage or the domain, `part`; empty where it has none.
    fn text(&self, part: &str, key: &str) -> &str {
        get_member(&self.representation, part)
            .and_then(|part| str_of(get_member(part, key)?))
            .unwrap_or_default()
    }

    fn number(&self, part: &str, key: &str) -> Option<i128> {
        match get_member(get_member(&self.representation, part)?, key)? {
            Value::Int(number) => number.decimal_unlimited().parse().ok(),
            text => str_of(text)?.parse().ok(),
        }
    }

    /// The domain's test of `f`, the text of a value of this column. A SQLite table that is not
    /// STRICT keeps a value of any storage class in any column.
    fn domain(&self, f: &str) -> Domain {
        use Domain::{Enforced, Outside};
        match (sqlite_class(self.text("storage", "kind")), self.range(f)) {
            (Some(class), Enforced) => Outside(format!("TYPEOF({f}) <> '{class}'")),
            (Some(class), Outside(test)) => Outside(format!("TYPEOF({f}) <> '{class}' OR {test}")),
            (_, range) => range,
        }
    }

    /// The part of [`Self::domain`] that a value of the storage's own kind can fail.
    fn range(&self, f: &str) -> Domain {
        use Domain::{Enforced, NotAdmitted, Outside};
        let outside = |tests: &[String]| match tests {
            [] => Enforced,
            tests => Outside(tests.join(" OR ")),
        };
        let kind = self.text("storage", "kind");
        match self.text("domain", "kind") {
            "int_range" => {
                let (Some(whole), Some(min), Some(max)) = (
                    whole(kind),
                    self.number("domain", "min"),
                    self.number("domain", "max"),
                ) else {
                    return NotAdmitted;
                };
                // MySQL reads 24 beside a YEAR as 2024.
                let f = match kind {
                    "my_year" => format!("CAST({f} AS SIGNED)"),
                    _ => f.to_owned(),
                };
                let mut tests = Vec::new();
                if min > whole.0 {
                    tests.push(format!("{f} < {min}"));
                }
                if max < whole.1 {
                    tests.push(format!("{f} > {max}"));
                }
                outside(&tests)
            }
            "bool01" => match kind {
                "my_bool01" | "sqlite_bool01" => Outside(format!("{f} NOT IN (0, 1)")),
                "pg_bool" | "arrow_bool" => Enforced,
                _ => NotAdmitted,
            },
            "text" => {
                let Some(most) = self.number("domain", "max_characters") else {
                    return NotAdmitted;
                };
                match kind {
                    _ if longest(kind).is_some_and(|longest| longest <= most) => Enforced,
                    // The length of a `my_text` is in bytes, no fewer than its characters.
                    "pg_text" | "pg_varchar" | "pg_char" | "my_varchar" | "my_char" | "my_text" => {
                        match self.number("storage", "length") {
                            Some(length) if length <= most => Enforced,
                            // No trailing space of a `char(n)` counts, as in its value.
                            _ => Outside(format!("CHAR_LENGTH({f}) > {most}")),
                        }
                    }
                    "arrow_string" => Outside(format!("LENGTH({f}) > {most}")),
                    // SQLite counts the characters before the first NUL, which no value holds.
                    "sqlite_text" => {
                        Outside(format!("LENGTH({f}) > {most} OR INSTR({f}, CHAR(0)) > 0"))
                    }
                    _ => NotAdmitted,
                }
            }
            "decimal" => match kind {
                "pg_numeric" => {
                    let digits = |key| usize::try_from(self.number("domain", key)?).ok();
                    let (Some(precision), Some(scale)) = (digits("precision"), digits("scale"))
                    else {
                        return NotAdmitted;
                    };
                    let whole = "9".repeat(precision.saturating_sub(scale));
                    let whole = if whole.is_empty() { "0" } else { &whole };
                    let most = if scale == 0 {
                        whole.to_owned()
                    } else {
                        format!("{whole}.{}", "9".repeat(scale))
                    };
                    // PostgreSQL orders NaN and Infinity after every number.
                    Outside(format!(
                        "{f} > {most} OR {f} < -{most} OR {f} <> ROUND({f}, {scale})"
                    ))
                }
                "arrow_decimal128" => {
                    let digits = |key| self.number("domain", key);
                    let (Some(precision), Some(scale)) = (digits("precision"), digits("scale"))
                    else {
                        return NotAdmitted;
                    };
                    let bounds = [
                        ("<", self.text("domain", "min")),
                        (">", self.text("domain", "max")),
                    ];
                    // The type of the column holds each bound that its contract may declare.
                    let test = |(past, bound): (&str, &str)| {
                        format!("{f} {past} CAST('{bound}' AS DECIMAL({precision}, {scale}))")
                    };
                    let declared = bounds.into_iter().filter(|(_, bound)| !bound.is_empty());
                    outside(&declared.map(test).collect::<Vec<_>>())
                }
                "my_decimal" => Enforced,
                _ => {
                    let domain = get_member(&self.representation, "domain");
                    let stored = Storage::of(kind).zip(domain).and_then(|(storage, domain)| {
                        let (precision, scale) = self.digits()?;
                        let units = declared_units(domain, DecimalType { precision, scale })?;
                        let units = (i64::try_from(units.0).ok()?, i64::try_from(units.1).ok()?);
                        Some(storage.outside(f, u32::try_from(scale).ok()?, units))
                    });
                    stored.map_or(NotAdmitted, |tests| Outside(tests.join(" OR ")))
                }
            },
            "finite_float" => match kind {
                "pg_float8" => {
                    let values = ["NaN", "Infinity", "-Infinity"]
                        .map(|value| format!("CAST('{value}' AS pg_catalog.float8)"));
                    Outside(format!("{f} IN ({})", values.join(", ")))
                }
                "arrow_float64" => Outside(format!("ISNAN({f}) OR ISINF({f})")),
                "sqlite_real" => Outside(format!(
                    "{f} > 1.7976931348623157e308 OR {f} < -1.7976931348623157e308"
                )),
                "my_double" => Enforced,
                _ => NotAdmitted,
            },
            "date" => match kind {
                "pg_date" | "arrow_date32" => Outside(format!(
                    "{f} < DATE '{FIRST_DATE}' OR {f} > DATE '{LAST_DATE}'"
                )),
                "my_date" => Outside(format!(
                    "{f} < DATE '{FIRST_DATE}' OR {}",
                    no_calendar_day(f)
                )),
                "sqlite_date_text" => Outside(format!(
                    "{f} IS NOT DATE({f}) COLLATE BINARY OR {f} < '{FIRST_DATE}' COLLATE BINARY"
                )),
                _ => NotAdmitted,
            },
            "timestamp" => match kind {
                "pg_timestamp" | "arrow_timestamp_us" => Outside(format!(
                    "{f} < TIMESTAMP '{FIRST_TIMESTAMP}' OR {f} > TIMESTAMP '{LAST_TIMESTAMP}'"
                )),
                "my_datetime" => Outside(format!(
                    "{f} < TIMESTAMP '{FIRST_TIMESTAMP}' OR {f} > TIMESTAMP '{LAST_TIMESTAMP}' \
                     OR {}",
                    no_calendar_day(f)
                )),
                "sqlite_timestamp_text_us" => Outside(civil_text(f)),
                _ => NotAdmitted,
            },
            "instant" => match kind {
                "pg_timestamptz" | "arrow_timestamp_us_utc" => Outside(format!(
                    "{f} < TIMESTAMPTZ '{FIRST_TIMESTAMP}+00' \
                     OR {f} > TIMESTAMPTZ '{LAST_TIMESTAMP}+00'"
                )),
                "my_datetime" => Outside(format!(
                    "{f} < TIMESTAMP '{FIRST_TIMESTAMP}' OR {f} > TIMESTAMP '{LAST_TIMESTAMP}' \
                     OR {}",
                    no_calendar_day(f)
                )),
                // The type holds 1970 to 2038 and, where the SQL mode lets it, the zero date.
                "my_timestamp" => Outside(no_calendar_day(f)),
                "sqlite_instant_text_us" => Outside(civil_text(f)),
                "sqlite_instant_integer_us" => Outside(format!(
                    "{f} < {MIN_TIMESTAMP_TICKS} OR {f} > {MAX_TIMESTAMP_TICKS}"
                )),
                _ => NotAdmitted,
            },
            "uuid" => match kind {
                "pg_uuid" | "my_uuid_bytes" | "arrow_uuid_fixed_size_binary_16" => Enforced,
                "sqlite_uuid_blob" => Outside(format!("LENGTH({f}) <> 16")),
                _ => NotAdmitted,
            },
            // The rule of the enum has the test.
            "bytes" | "enum" => Enforced,
            "json" => match kind {
                "pg_json" | "pg_jsonb" | "my_json" => Enforced,
                _ => NotAdmitted,
            },
            _ => NotAdmitted,
        }
    }

    /// Whether a SQLite file holds a date or a time as text, in a column of any collation.
    fn time_text(&self) -> bool {
        matches!(
            self.text("storage", "kind"),
            "sqlite_date_text" | "sqlite_timestamp_text_us" | "sqlite_instant_text_us"
        )
    }

    /// Whether PostgreSQL gives a value with the spaces that fill the column. It leaves them out
    /// where it groups two values, compares one with another of such a column, or counts the
    /// characters of one.
    fn padded(&self) -> bool {
        self.storage() == Some("pg_char")
    }

    /// The logical type that [`key_term`] tells apart; `None` for a type without an equality.
    fn key_type(&self) -> Option<&'static str> {
        match self.text("storage", "kind") {
            "pg_text" | "pg_varchar" | "pg_char" => Some("Text"),
            "my_varchar" | "my_char" | "my_text" | "sqlite_text" => Some("Text"),
            "pg_enum" | "my_enum" => Some("Text"),
            _ if self.time_text() => Some("Text"),
            "pg_float8" | "my_double" | "sqlite_real" | "arrow_float64" => Some("Float"),
            "pg_json" | "pg_jsonb" | "my_json" | "arrow_json_utf8" => None,
            _ => Some(""),
        }
    }
}

/// The value of the key `column`, of the type `type_name`, that `family` compares and groups as
/// Pietto's `==` does: Text by its code points, and a MySQL Float with `-0.0` as `0.0` (a plain
/// GROUP BY splits them beside a wide key or in a MEMORY temporary table). DuckDB columns come
/// from the route's own registration and have no collation, and its Float key is `0.0` for both
/// zeros, as in its other statements.
// server fault: two-zeros-as-keys
#[must_use]
pub fn key_term(family: &str, type_name: &str, column: String) -> String {
    match (family, type_name) {
        ("postgres", "Text") => format!("{column} COLLATE \"C\""),
        ("mysql", "Text") => format!("{column} COLLATE utf8mb4_0900_bin"),
        ("mysql", "Float") => one_zero(&column),
        ("duckdb", "Float") => format!("{column}{ONE_ZERO}"),
        ("sqlite", "Text") => format!("{column} COLLATE BINARY"),
        _ => column,
    }
}

/// A Float with `-0.0` as `0.0`, and what else its column holds as it is.
fn one_zero(column: &str) -> String {
    format!("CASE WHEN {column} = 0 THEN 0e0 ELSE {column} END")
}

/// The statement that counts one violation where the catalog gives the column of `field` of `table`
/// no collation of the name that the contract declares, and the one that selects the column and
/// that name then; `None` on a target without such a premise. A superuser may run them, so on
/// PostgreSQL each name stands with its schema: no `search_path` leads to what another role made.
pub(super) fn collation_statements(
    dialect: &str,
    table: &Table,
    field: &str,
) -> Option<(String, String)> {
    let column = table.columns.iter().find(|column| column.name == field)?;
    let shape = Shape {
        dialect,
        tables: &[],
    };
    let literal = |text: &str| match dialect {
        "mysql" => _render_text_literal(text).ok(),
        _ => Some(format!("'{}'", text.replace('\'', "''"))),
    };
    let relation = format!(
        "{}.{}",
        shape.quote(&table.namespace),
        shape.quote(&table.name)
    );
    let (columns, [of, by]) = match dialect {
        "postgres" => {
            let relation = format!("{}::pg_catalog.regclass", literal(&relation)?);
            let columns = POSTGRES_COLLATIONS_SQL.replace("$1::oid", &relation);
            (columns, ["attname", "collname"])
        }
        "mysql" => {
            let [namespace, name] = [&table.namespace, &table.name].map(|name| literal(name));
            let columns = MYSQL_COLLATIONS_SQL
                .replace("TABLE_SCHEMA=%s", &format!("TABLE_SCHEMA={}", namespace?))
                .replace("TABLE_NAME=%s", &format!("TABLE_NAME={}", name?));
            (columns, ["COLUMN_NAME", "COLLATION_NAME"])
        }
        _ => return None,
    };
    let (name, collation) = (
        literal(&column.column)?,
        literal(column.text("domain", "collation"))?,
    );
    let quote = |name| shape.quote(name);
    let (is, count) = match dialect {
        "postgres" => ("OPERATOR(pg_catalog.=)", "pg_catalog.count"),
        _ => ("=", "COUNT"),
    };
    let tail = format!(
        "(SELECT 1 AS {}) AS {} WHERE NOT EXISTS (SELECT 1 FROM ({columns}) AS {c} WHERE {c}.{} {is} {name} AND {c}.{} {is} {collation})",
        quote("one"),
        quote("d"),
        quote(of),
        quote(by),
        c = quote("c"),
    );
    let count = format!(
        "{} {count}(*) AS {} FROM {tail}",
        shape.select(),
        quote("violations"),
    );
    let rows = format!(
        "{} {name} AS {}, {collation} AS {} FROM {tail}",
        shape.select(),
        quote("column"),
        quote("collation"),
    );
    project_check_verification::holds_collation(dialect, table, field, &count, &rows)
        .then_some((count, rows))
}

/// The name of that check.
pub(super) fn collation_name(table: &Table, field: &str) -> String {
    format!("{}.{field}.{COLLATION}", table.source)
}

/// The member of `checks` for the collation that the contract declares of `field` of `table`.
fn collation_check(
    dialect: &str,
    table: &Table,
    field: &str,
    roles: &[PremiseRole],
) -> Option<Value> {
    let (sql, rows_sql) = collation_statements(dialect, table, field)?;
    let sources = Value::Array(vec![table.value()]);
    let roles = roles.iter().map(|role| string(role.value())).collect();
    Some(object(vec![
        ("name", string(&collation_name(table, field))),
        ("kind", string(COLLATION)),
        ("form", Value::Null),
        ("source", string(&table.source)),
        ("relation", table.relation()),
        ("fields", Value::Array(vec![string(field)])),
        ("roles", Value::Array(roles)),
        ("sql", string(&sql)),
        ("sources", sources.clone()),
        ("rows_sql", string(&rows_sql)),
        ("rows_sources", sources),
    ]))
}

/// A statement and the sources it reads: on DuckDB the relation `pietto_arrow_N` is the source at
/// N, counted from 0.
pub(super) struct Statement {
    pub sql: String,
    pub sources: Vec<Arc<Table>>,
    /// The one of `sources` that its rows come from ([`leading_source`]).
    pub lead: Option<Arc<Table>>,
    /// The emission of a rule's query; `None` for a fixed statement, whose sources are the rule's
    /// and then a coverage's parent.
    pub outcome: Option<Outcome>,
}

/// The writer of the fixed statements over `tables`: the subject, then a coverage's parent.
struct Shape<'a> {
    dialect: &'a str,
    tables: &'a [Arc<Table>],
}

impl Shape<'_> {
    fn quote(&self, name: &str) -> String {
        let mark = match self.dialect {
            "mysql" | "sqlite" => '`',
            _ => '"',
        };
        let doubled = name.replace(mark, &format!("{mark}{mark}"));
        format!("{mark}{doubled}{mark}")
    }

    /// `RELATION AS "s"`, the table that the source at `at` reads; DuckDB reads the relation that
    /// its route registers for the source's position.
    fn table(&self, at: usize, alias: &str) -> Option<String> {
        let table = self.tables.get(at)?;
        let relation = if self.dialect == "duckdb" {
            let position = i64::try_from(at).ok()?;
            format!(
                "temp.main.{}",
                self.quote(&project_duckdb_sql::relation(position))
            )
        } else {
            format!(
                "{}.{}",
                self.quote(&table.namespace),
                self.quote(&table.name)
            )
        };
        Some(format!("{relation} AS {}", self.quote(alias)))
    }

    /// The column of `field` of the source at `at`; DuckDB's are numbered across the sources.
    fn column(&self, at: usize, alias: &str, field: &str) -> Option<(&Column, String)> {
        let columns = &self.tables.get(at)?.columns;
        let ordinal = columns.iter().position(|column| column.name == field)?;
        let column = &columns[ordinal];
        let name = if self.dialect == "duckdb" {
            let before = self.tables[..at].iter().map(|table| table.columns.len());
            format!("c{}", before.sum::<usize>() + ordinal)
        } else {
            column.column.clone()
        };
        let read = format!("{}.{}", self.quote(alias), self.quote(&name));
        let read = match column.storage() {
            Some("pg_enum") => format!("CAST({read} AS pg_catalog.text)"),
            Some("my_enum") => format!("CAST({read} AS CHAR CHARACTER SET utf8mb4)"),
            _ => read,
        };
        Some((column, read))
    }

    fn label(&self, label: &str) -> Option<String> {
        match self.dialect {
            "mysql" => _render_text_literal(label).ok(),
            _ => Some(format!("'{}'", label.replace('\'', "''"))),
        }
    }

    fn key(&self, at: usize, alias: &str, field: &str) -> Option<String> {
        let (column, text) = self.column(at, alias, field)?;
        Some(key_term(self.dialect, column.key_type()?, text))
    }

    /// The first word of a statement, with the switches that a MySQL statement pins.
    fn select(&self) -> String {
        match self.dialect {
            "mysql" => format!("SELECT {MYSQL_HINT}"),
            _ => "SELECT".to_owned(),
        }
    }

    fn count(&self) -> String {
        format!(
            "{} COUNT(*) AS {} FROM",
            self.select(),
            self.quote("violations")
        )
    }

    /// The count and the rows of the subject where `test` holds.
    fn rows_where(&self, test: &str) -> Option<(String, String)> {
        self.joined_rows("", test)
    }

    /// The same with a `join` after the subject, whose matches `test` leaves out.
    fn joined_rows(&self, join: &str, test: &str) -> Option<(String, String)> {
        let outputs = (self.tables.first()?.columns.iter())
            .map(|column| {
                let (_, text) = self.column(0, "s", &column.name)?;
                let shown = if column.padded() {
                    unpadded(&text)
                } else {
                    text
                };
                Some(format!("{shown} AS {}", self.quote(&column.name)))
            })
            .collect::<Option<Vec<_>>>()?;
        let tail = format!("{}{join} WHERE {test}", self.table(0, "s")?);
        Some((
            format!("{} {tail}", self.count()),
            format!("{} {} FROM {tail}", self.select(), outputs.join(", ")),
        ))
    }

    /// The count and the rows of the values of `fields`, none of them NULL, that more than one row
    /// of the subject has.
    fn repeated(&self, fields: &[String]) -> Option<(String, String)> {
        let (mut outputs, mut present, mut keys) = (Vec::new(), Vec::new(), Vec::new());
        for field in fields {
            let key = self.key(0, "s", field)?;
            let (column, text) = self.column(0, "s", field)?;
            let shown = match (self.dialect, column.key_type()?) {
                ("postgres", "Float") => format!("{key}{ONE_ZERO}"),
                // A column of a SQLite file may hold a text, which a sum would turn into a number.
                ("sqlite", "Float") => one_zero(&key),
                // Each row of the group has it, and the key itself stays one that an index orders.
                _ if column.padded() => format!("ANY_VALUE({})", unpadded(&text)),
                // The other targets compare the shown value itself.
                _ => key.clone(),
            };
            outputs.push(format!("{shown} AS {}", self.quote(field)));
            present.push(format!("{text} IS NOT NULL"));
            keys.push(key);
        }
        outputs.push(format!("COUNT(*) AS {}", self.quote(&rows_output(fields))));
        let tail = format!(
            "FROM {} WHERE {} GROUP BY {} HAVING COUNT(*) > 1",
            self.table(0, "s")?,
            present.join(" AND "),
            keys.join(", ")
        );
        let groups = match self.dialect {
            "mysql" => MYSQL_GROUPS,
            _ => "SELECT",
        };
        Some((
            format!(
                "{} ({groups} 1 AS {} {tail}) AS {}",
                self.count(),
                self.quote("one"),
                self.quote("d")
            ),
            format!(
                "{} {} {tail}",
                groups.replacen("SELECT", &self.select(), 1),
                outputs.join(", ")
            ),
        ))
    }

    /// The count and the rows of the subject with no match in the parent.
    fn unmatched(&self, coverage: &Coverage) -> Option<(String, String)> {
        let parent = usize::from(self.tables.len() > 1);
        let mut tests = (coverage.guarded.iter())
            .map(|field| Some(format!("{} IS NOT NULL", self.column(0, "s", field)?.1)))
            .collect::<Option<Vec<_>>>()?;
        let equal = (coverage.fields.iter())
            .map(|(held, field)| {
                let sides = [(parent, "q", field), (0, "s", held)];
                let types = sides.map(|(at, alias, field)| self.column(at, alias, field));
                let kept = (types.each_ref()).map(|side| side.as_ref()?.0.kept_units());
                let [of, child] = sides.map(|(at, alias, field)| self.key(at, alias, field));
                let (mut of, mut child) = (of?, child?);
                // The test that a number has no decimal place more than the parent keeps.
                let mut whole = String::new();
                // Beside a `varchar` PostgreSQL compares a `char(n)` as if neither had a space at
                // its end.
                if let [Some((left, parent)), Some((right, own))] = &types {
                    if left.padded() && !right.padded() {
                        of = key_term(self.dialect, "Text", unpadded(parent));
                    } else if right.padded() && !left.padded() {
                        child = key_term(self.dialect, "Text", unpadded(own));
                    }
                }
                if self.dialect == "mysql"
                    && let [Some((left, _)), Some((right, _))] = &types
                    && let Some(left) = left.digits()
                    && let Some(right) = right.digits()
                {
                    // MySQL may compare two Decimals of other digits in a type that holds neither.
                    let casts =
                        quiet_casts(&[left, right].map(|held| Operand::Decimal(Some(held))))?;
                    for (side, cast) in [&mut of, &mut child].into_iter().zip(casts) {
                        if let Some((precision, scale)) = cast {
                            *side = format!("CAST({side} AS DECIMAL({precision}, {scale}))");
                        }
                    }
                }
                if let [Some((left, _)), Some((right, _))] = types {
                    // MySQL looks an index up by a time rounded to the places of the column.
                    if let (Some(left), Some(right)) = (left.time_storage(), right.time_storage())
                        && left != right
                    {
                        (of, child) = (whole_time(&of), whole_time(&child));
                    }
                    // One `Instant` is a text and a number in two files. The parent's stands alone, as
                    // a Decimal's does below.
                    match [left, right].map(|column| column.storage() == Some(EPOCH)) {
                        [false, true] => {
                            child = key_term("sqlite", "Text", format!("({})", time_text(&child)));
                        }
                        [true, false] => {
                            child = time_micros(&self.column(0, "s", held)?.1, "+");
                        }
                        // Beside a `DATE` SQLite finds no parent by the index of a `TEXT`.
                        _ if right.time_text() => child = format!("+{child}"),
                        _ => {}
                    }
                }
                // One number of two storages or scales is not one stored value. The parent's column
                // stands alone, so that SQLite finds the value in an index of it.
                if let [Some(left), Some(right)] = kept
                    && left != right
                {
                    let ((storage, scale), (from, places)) = (left, right);
                    let units = from.units(&child, places);
                    let factor = power(places.abs_diff(scale));
                    let moved = match places.cmp(&scale) {
                        Ordering::Less => format!("({units} * {factor})"),
                        Ordering::Equal => units,
                        Ordering::Greater => {
                            whole = format!(" AND {units} % {factor} = 0");
                            format!("({units} / {factor})")
                        }
                    };
                    child = storage.stored(&moved, scale);
                    if storage == Storage::Text {
                        child = format!("({child})");
                    }
                }
                // The parent's texts are compared by their characters, whatever their collation.
                if let [Some((Storage::Text, _)), _] = kept {
                    child = key_term("sqlite", "Text", child);
                }
                Some((of, child, whole))
            })
            .collect::<Option<Vec<_>>>()?;
        let table = self.table(parent, "q")?;
        // SQLite makes no index for a NOT EXISTS, and without one it reads the parent once for each
        // row. It makes one for a JOIN, which also takes an index of one of several fields. But a
        // row joins each of its matches, so this is for a parent with a key: then it has one at most.
        if self.dialect == "sqlite" && coverage.keyed && equal.len() > 1 {
            // It compares a column without a type, as in the copy that `sqlite_file` makes of a
            // view, by the type of the other one, and then takes no index of it. A value behind a
            // `+` has no type and stays the same.
            let on: Vec<_> = (equal.iter())
                .map(|(of, child, whole)| {
                    format!("{of} = +{}{whole}", child.trim_start_matches('+'))
                })
                .collect();
            let (_, field) = coverage.fields.first()?;
            tests.push(format!("{} IS NULL", self.column(parent, "q", field)?.1));
            let join = format!(" LEFT JOIN {table} ON {}", on.join(" AND "));
            return self.joined_rows(&join, &tests.join(" AND "));
        }
        tests.push(if self.dialect == "sqlite" {
            // It finds the values by an index that begins with these columns, or by one that it makes
            // once for the statement. A CASE takes NULL for false. To tell the two apart, as for an
            // `IS NOT 1`, SQLite reads the whole parent for each row of two fields without a match.
            // It would read the word of an `IS NOT TRUE` as a column so named.
            let columns = (coverage.fields.iter())
                .map(|(_, field)| Some(self.column(parent, "q", field)?.1))
                .collect::<Option<Vec<_>>>()?;
            let values: Vec<_> = equal.iter().map(|(_, child, _)| child.as_str()).collect();
            let whole: String = equal.iter().map(|(.., whole)| whole.as_str()).collect();
            format!(
                "CASE WHEN ({}) IN (SELECT {} FROM {table}){whole} THEN 0 ELSE 1 END",
                values.join(", "),
                columns.join(", ")
            )
        } else {
            let equal = equal.iter().map(|(of, child, _)| format!("{of} = {child}"));
            let equal = equal.collect::<Vec<_>>().join(" AND ");
            format!("NOT EXISTS (SELECT 1 FROM {table} WHERE {equal})")
        });
        self.rows_where(&tests.join(" AND "))
    }

    /// The count and the rows of what violates `rule`; `None` where the target has no fixed
    /// statement for it.
    fn statements(&self, rule: &DataRule) -> Option<(String, String)> {
        match rule.kind {
            RuleKind::NotNull => {
                let (column, field) = self.column(0, "s", rule.fields.first()?)?;
                let test = match column.text("storage", "kind") {
                    "my_date" | "my_datetime" | "my_timestamp" => DATE_IS_NULL,
                    _ => "IS NULL",
                };
                self.rows_where(&format!("{field} {test}"))
            }
            RuleKind::Domain => {
                let (column, field) = self.column(0, "s", rule.fields.first()?)?;
                let Domain::Outside(test) = column.domain(&field) else {
                    return None;
                };
                self.rows_where(&format!("{field} IS NOT NULL AND ({test})"))
            }
            RuleKind::Unique => self.repeated(&rule.fields),
            RuleKind::Check => self.unmatched(rule.coverage.as_ref()?),
            // MySQL stores a text that is no label as `''.
            RuleKind::Enum => {
                let (column, field) = self.column(0, "s", rule.fields.first()?)?;
                let Value::Array(labels) =
                    get_member(get_member(&column.representation, "domain")?, "labels")?
                else {
                    return None;
                };
                let labels = (labels.iter())
                    .map(|label| self.label(str_of(label)?))
                    .collect::<Option<Vec<_>>>()?;
                let key = key_term(self.dialect, "Text", field.clone());
                self.rows_where(&format!(
                    "{field} IS NOT NULL AND ({key} NOT IN ({}))",
                    labels.join(", ")
                ))
            }
            RuleKind::ShapeCheck | RuleKind::TypeEnsure => None,
        }
    }
}

fn whole_time(column: &str) -> String {
    format!("CAST({column} AS DATETIME(6))")
}

/// The value of a `char(n)` of PostgreSQL, its text without the spaces that fill the column.
fn unpadded(column: &str) -> String {
    format!("CAST({column} AS pg_catalog.text)")
}

/// The sources that the fixed statements of `rule` read, by their names in its module, and the
/// fields they read of each.
fn fixed_reads(rule: &DataRule, facts: &ModuleFacts<'_>) -> Vec<(String, Vec<String>)> {
    let subject = &rule.subject;
    if rule.kind == RuleKind::Unique {
        return vec![(subject.clone(), rule.fields.clone())];
    }
    let mut reads = vec![(subject.clone(), facts.fields(subject))];
    if let Some(coverage) = &rule.coverage {
        let mut fields: Vec<String> = Vec::new();
        for (_, field) in &coverage.fields {
            if !fields.contains(field) {
                fields.push(field.clone());
            }
        }
        reads.push((coverage.parent.clone(), fields));
    }
    reads
}

/// Whether a fixed statement of `rule` reads the field `name` of its source at `at`: its count the
/// fields that the rule is about, its `rows` those that it selects as well. A coverage whose parent
/// is its own source has one source, `alone`.
fn reads_column(rule: &DataRule, (at, alone): (usize, bool), name: &str, rows: bool) -> bool {
    let of_rule = rule.fields.iter().any(|field| field == name);
    match &rule.coverage {
        Some(coverage) if at > 0 => coverage.fields.iter().any(|(_, of)| of == name),
        _ if rows && rule.kind != RuleKind::Unique => true,
        Some(coverage) => {
            of_rule || (coverage.fields.iter()).any(|(own, of)| own == name || alone && of == name)
        }
        None => of_rule,
    }
}

/// The output that counts the rows of a repeated key: `rows`, or `rows_` and so on beside a key
/// field of that name in any case.
#[must_use]
pub fn rows_output(fields: &[String]) -> String {
    let mut count = "rows".to_owned();
    while fields.iter().any(|field| field.to_lowercase() == count) {
        count.push('_');
    }
    count
}

/// The queries that hold a rule in a [`Batch`].
#[derive(Clone)]
enum Queries {
    /// The query of its violating rows and the one that counts them.
    General { rows: String, count: String },
    /// For each source of its fixed statements, the query that reads the source's fields.
    Fixed(Vec<String>),
}

/// Some rules in a second analysis of their project.
struct Batch {
    /// Each rule by its place in the selection, and the queries that hold it.
    rules: HashMap<usize, Queries>,
    context: Emitted<_EmissionContext>,
    /// `context` under the contract that the queries of [`Queries::Fixed`] read.
    fixed: Option<_EmissionContext>,
}

type Emitted<T> = Result<T, Arc<EmissionOutcome>>;

/// A data rule with its verified statements, as `check()` runs them.
pub struct ProjectCheck {
    pub module: PyStr,
    pub name: String,
    pub kind: &'static str,
    /// The module and the name of what the rule is about.
    pub source: (PyStr, String),
    /// The namespace and the name of its table, where it is a source.
    pub relation: Option<(String, String)>,
    /// The columns of the rule's fields in that table.
    pub columns: Vec<String>,
    pub count: ProjectCheckStatement,
    pub rows: ProjectCheckStatement,
}

pub enum ProjectCheckStatement {
    /// The statement of a query and the tables it reads.
    Query {
        outcome: Outcome,
        tables: Vec<Arc<Table>>,
    },
    /// A fixed statement and the tables it reads, each with the places of the columns it reads of
    /// it. It relies on nothing: it counts the values that break a declaration.
    Fixed(String, Vec<(Arc<Table>, Vec<usize>)>),
}

impl ProjectCheckStatement {
    fn tables(&self) -> Vec<Arc<Table>> {
        match self {
            Self::Query { tables, .. } => tables.clone(),
            Self::Fixed(_, reads) => reads.iter().map(|(table, _)| table.clone()).collect(),
        }
    }
}

impl ProjectCheck {
    /// The sources that the statements read.
    pub(super) fn tables(&self) -> Vec<Arc<Table>> {
        [self.count.tables(), self.rows.tables()].concat()
    }
}

/// The sources and the premises that a query describes for the fixed statements over it.
type Described = (Vec<Arc<Table>>, Vec<Arc<Premise>>);

/// The verified emission of one query that holds a rule.
struct Read {
    outcome: Outcome,
    sql: String,
    sources: Vec<Arc<Table>>,
    lead: Option<Arc<Table>>,
    premises: Vec<Arc<Premise>>,
}

/// The source that the rows of `plan`'s result come from: its first input, that one's first input
/// and so on, past an input that reads no source. A `let` that the SQL writes first is a later
/// input.
fn leading_source(plan: &ProjectSQLPlan) -> Option<&Arc<ProjectSQLSourceBinding>> {
    let mut seen = HashSet::new();
    let mut pending = vec![&plan.exports.first()?.owner];
    while let Some(at) = pending.pop() {
        let source = plan.sources.iter().find(|source| source.r#ref == *at);
        if source.is_some() {
            return source;
        }
        if seen.insert(at) {
            let inputs = plan.input_uses.iter().filter(|input| input.consumer == *at);
            let reads = (plan.expression_block_uses.iter()).filter(|read| read.consumer == *at);
            let producers =
                (inputs.map(|input| &input.producer)).chain(reads.map(|read| &read.producer));
            pending.extend(producers.rev());
        }
    }
    None
}

/// What an attempt of all of a project's rules on a server opens with.
pub struct Carrier {
    /// A verified query, which the attempt never runs.
    pub query: Outcome,
    /// The sources that only the rules read.
    pub others: Vec<Arc<BoundSource>>,
}

/// The selected rules of a project, ready to emit one by one.
pub(super) struct Checks<'a> {
    context: &'a _EmissionContext,
    dialect: &'a str,
    rewrite_rules: &'a str,
    rules: Vec<&'a ProjectRule>,
    batches: Vec<Batch>,
    /// The contract of the queries of [`Queries::Fixed`] ([`with_rows_promised`]).
    promised: Arc<Vec<u8>>,
    /// What the queries of [`Queries::Fixed`] describe, by batch, module and name: the rules of
    /// one source share its query.
    reads: RefCell<HashMap<(usize, usize, String), Emitted<Described>>>,
}

impl<'a> Checks<'a> {
    /// The `rules` of `context`'s project in as few analyses as hold them, each of at most about
    /// [`BATCH_NODES`] more nodes: where the queries of one rule fail the analysis, halving finds
    /// it, and it alone is refused.
    pub(super) fn new(
        context: &'a _EmissionContext,
        rules: Vec<&'a ProjectRule>,
        dialect: &'a str,
        rewrite_rules: &'a str,
    ) -> Self {
        let mut checks = Self {
            context,
            dialect,
            rewrite_rules: rules_of_checks(rewrite_rules),
            batches: Vec::new(),
            promised: with_rows_promised(&context.contract_bytes),
            reads: RefCell::default(),
            rules,
        };
        let Some(inputs) = &context.rules else {
            return checks;
        };
        let facts = ProjectFacts::new(context);
        let mut pending = vec![(0..checks.rules.len()).collect::<Vec<_>>()];
        while let Some(members) = pending.pop() {
            if members.is_empty() {
                continue;
            }
            let (batch, later) = checks.batch(inputs, &facts, &members);
            if batch.context.is_err() && members.len() > 1 {
                let (first, second) = members.split_at(members.len() / 2);
                pending.extend([second.to_vec(), first.to_vec()]);
                continue;
            }
            pending.push(later);
            if let Ok(context) = &batch.context {
                // A failed check records no mark: each emission then fails it again.
                let _ = check_analysis_bundle(&context.bundle);
            }
            checks.batches.push(batch);
        }
        checks
    }

    /// The second analysis that holds the queries of the rules at the first of `members`, and the
    /// members that it leaves for another.
    fn batch(
        &self,
        inputs: &RuleInputs,
        facts: &ProjectFacts,
        members: &[usize],
    ) -> (Batch, Vec<usize>) {
        let context = self.context;
        let mut ast = (*context.ast).clone();
        let full = ast.len() + ast.len().max(BATCH_NODES);
        let mut modules: IndexMap<usize, Vec<usize>> = IndexMap::new();
        for &member in members {
            let position = self.rules[member].position;
            modules.entry(position).or_default().push(member);
        }
        let mut held = HashMap::new();
        let mut scripts = IndexMap::new();
        let mut refused = Vec::new();
        let mut later = Vec::new();
        for (position, members) in modules {
            let room = full.saturating_sub(ast.len());
            if room == 0 {
                later.extend(members);
                continue;
            }
            let path = &context.modules[position].path;
            let Some(parsed) = inputs.parsed(path) else {
                continue;
            };
            let module = facts.module(context, inputs, position);
            let rules: Vec<DataRule> = (members.iter())
                .map(|&member| self.rules[member].rule.clone())
                .collect();
            // SQLite takes the test in the query's own `where`, also after a JOIN.
            let staged = self.dialect != "sqlite";
            let violations =
                violation_queries(&mut ast, parsed, &module, &rules, room, staged, true);
            refused.extend(violations.diagnostics);
            later.extend(&members[violations.queries.len()..]);
            let mut script = ast.get(violations.script).clone();
            let mut names = HashSet::new();
            for ((&member, rule), found) in members.iter().zip(&rules).zip(violations.queries) {
                let queries = if let Some(Violations {
                    rows,
                    count: Some(count),
                    ..
                }) = found
                {
                    Queries::General { rows, count }
                } else {
                    let span = pietto_semantic::py::span(&ast, rule.declaration).clone();
                    let mut reads = Vec::new();
                    for (source, fields) in fixed_reads(rule, &module) {
                        let name = format!("source {source} {}", fields.join(" "));
                        if names.insert(name.clone()) {
                            let query = row_query(&mut ast, name.clone(), &source, &fields, &span);
                            script.definitions.push(query);
                        }
                        reads.push(name);
                    }
                    Queries::Fixed(reads)
                };
                held.insert(member, queries);
            }
            scripts.insert(path.clone(), ast.push(script));
        }
        let context = if refused.is_empty() {
            with_scripts(context, inputs, ast, &scripts, None)
        } else {
            Err(_normalized_failure("BLOCKED", &refused, &[], &[], None))
        };
        let batch = Batch {
            rules: held,
            fixed: context.as_ref().ok().map(|context| {
                let mut fixed = context.clone();
                fixed.contract_bytes = self.promised.clone();
                fixed
            }),
            context,
        };
        (batch, later)
    }

    /// The status and the document of the rule at `at` in the selection.
    pub(super) fn emit(&self, at: usize) -> (String, Vec<u8>) {
        let ProjectRule { module, rule, .. } = self.rules[at];
        let read = self.reads_of(at);
        self.answer(&read, || {
            let check = self.check(at, &[])?;
            self.document(&read, owner_value(module, KIND, &rule.name), vec![check])
        })
    }

    /// The status and the document of what holds the SQL of the relations at `read`.
    fn answer(
        &self,
        read: &HashSet<Span>,
        document: impl FnOnce() -> Emitted<Vec<u8>>,
    ) -> (String, Vec<u8>) {
        item(|| {
            document().map_or_else(
                |refused| {
                    let refused = self.refusal(read, &refused);
                    let status = refused.status.clone();
                    let outcome = Outcome::EmissionOutcome(refused);
                    (status, serialize_emission(&outcome))
                },
                |document| (VERIFIED.to_owned(), document),
            )
        })
    }

    /// Where the rule at `at` stands, and the tables and queries whose SQL its statements hold.
    fn reads_of(&self, at: usize) -> HashSet<Span> {
        let read = self.batches.iter().find_map(|batch| {
            // A fixed statement reads the sources alone.
            let Queries::General { rows, .. } = batch.rules.get(&at)? else {
                return None;
            };
            // The script of the rules holds each relation where the project's module does.
            let context = batch.context.as_ref().ok()?;
            let owner = context.owner(self.rules[at].position, rows)?;
            planned_relations(&context.ast, &context.bundle, owner)
        });
        let mut read = read.unwrap_or_default();
        let rule = self.rules[at].rule.declaration;
        read.insert(pietto_semantic::py::span(&self.context.ast, rule).clone());
        read
    }

    /// The project's `found` diagnostics that the document of a rule lists, which stands at
    /// `read` with the relations whose SQL its statements hold: the warnings of the queries that
    /// hold the rules speak of no table or query of the project.
    fn listed(&self, read: &HashSet<Span>, found: &[Arc<Diagnostic>]) -> Vec<Arc<Diagnostic>> {
        statement_diagnostics(&self.context.ast, &self.context.bundle, read, found)
    }

    /// `refused` with the project's own diagnostics.
    fn refusal(&self, read: &HashSet<Span>, refused: &EmissionOutcome) -> Arc<EmissionOutcome> {
        let mut diagnostics = self.context.diagnostics.clone();
        let errors = refused.diagnostics.iter();
        diagnostics.extend(
            errors
                .filter(|item| item.severity == Severity::Error)
                .cloned(),
        );
        let failed = _normalized_failure(
            &refused.status,
            &diagnostics,
            &refused.cli_errors,
            &refused.blockers,
            refused.family.as_deref(),
        );
        listed(failed, &|found| self.listed(read, found))
    }

    fn blocked(&self, at: usize, code: &str, detail: &str) -> Arc<EmissionOutcome> {
        self.blocked_at(self.rules[at].rule.declaration, code, detail)
    }

    fn blocked_at(&self, declaration: NodeId, code: &str, detail: &str) -> Arc<EmissionOutcome> {
        let span = pietto_semantic::py::span(&self.context.ast, declaration).clone();
        let blocker = Blocker::new(code, detail, BlockerSubject::Other, Some(span));
        let blockers = [Arc::new(blocker)];
        _normalized_failure("BLOCKED", &[], &[], &blockers, Some(self.dialect))
    }

    /// The count and the rows of the rule at `at`.
    fn statements(&self, at: usize) -> Emitted<(Statement, Statement)> {
        let ProjectRule { position, rule, .. } = self.rules[at];
        let lost = || self.blocked(at, "PIE-B1008", SHAPE_MISMATCH);
        let batches = &mut self.batches.iter().enumerate();
        let Some((index, batch)) = batches.find(|(_, batch)| batch.rules.contains_key(&at)) else {
            return Err(lost());
        };
        let context = batch.context.as_ref().map_err(Arc::clone)?;
        let names = match &batch.rules[&at] {
            Queries::General { rows, count } => {
                let read = |name: &str| self.read(at, context, *position, name);
                let (rows, count) = (read(rows)?, read(count)?);
                let statement = |read: Read| Statement {
                    sql: read.sql,
                    sources: read.sources,
                    lead: read.lead,
                    outcome: Some(read.outcome),
                };
                return Ok((statement(count), statement(rows)));
            }
            Queries::Fixed(names) => names,
        };
        let context = batch.fixed.as_ref().ok_or_else(lost)?;
        let mut tables: Vec<Arc<Table>> = Vec::new();
        let mut premises = Vec::new();
        for name in names {
            let key = (index, *position, name.clone());
            let known = self.reads.borrow().get(&key).cloned();
            let found = known.unwrap_or_else(|| {
                let found = self.read(at, context, *position, name);
                let found = found.map(|read| (read.sources, read.premises));
                self.reads.borrow_mut().insert(key, found.clone());
                found
            })?;
            premises = found.1;
            for table in found.0 {
                let same = |known: &Arc<Table>| {
                    known.module == table.module && known.source == table.source
                };
                if !tables.iter().any(same) {
                    tables.push(table);
                }
            }
        }
        self.environment(rule.declaration, &premises)?;
        let shape = Shape {
            dialect: self.dialect,
            tables: &tables,
        };
        let Some((sql, rows_sql)) = shape.statements(rule) else {
            return Err(self.blocked(at, "PIE-B1003", NOT_ADMITTED));
        };
        if !project_check_verification::holds(self.dialect, rule, &tables, &sql, &rows_sql) {
            return Err(lost());
        }
        let limits = ResourceLimits::for_server(self.dialect).checked(&premises);
        let most = limits.ok_or_else(lost)?.sql_bytes;
        if [&sql, &rows_sql]
            .iter()
            .any(|sql| i64::try_from(sql.len()).is_ok_and(|bytes| bytes > most))
        {
            return Err(self.blocked(at, "PIE-B1007", "sql_byte_limit_exceeded"));
        }
        let statement = |sql| Statement {
            sql,
            sources: tables.clone(),
            lead: tables.first().cloned(),
            outcome: None,
        };
        Ok((statement(sql), statement(rows_sql)))
    }

    /// The fixed statements call built-in functions and operators, as the contract must promise
    /// for any statement that computes.
    fn environment(&self, declaration: NodeId, premises: &[Arc<Premise>]) -> Emitted<()> {
        let mut found = premises
            .iter()
            .filter(|premise| premise.key == "operator_environment")
            .peekable();
        if found.peek().is_none() {
            let missing = "operator_environment_premise_missing";
            return Err(self.blocked_at(declaration, "PIE-B1004", missing));
        }
        let admitted = |premise: &Arc<Premise>| {
            retained_json(&premise.value).is_some_and(|value| is_str(&value, "builtin_only"))
        };
        if !found.all(admitted) {
            let mismatch = "operator_environment_premise_mismatch";
            return Err(self.blocked_at(declaration, "PIE-B1005", mismatch));
        }
        Ok(())
    }

    /// The verified emission of the query `name` of the module at `position`.
    fn read(
        &self,
        at: usize,
        context: &_EmissionContext,
        position: usize,
        name: &str,
    ) -> Emitted<Read> {
        let lost = || self.blocked(at, "PIE-B1008", SHAPE_MISMATCH);
        let outcome = _emit_owner_at(
            EMIT_OWNER_FRAMES,
            context,
            context.owner(position, name).ok_or_else(lost)?,
            self.dialect,
            // The statements of a rule hold the literals of its condition.
            ProjectSQLLiteralPolicy::PreserveLiterals,
            self.rewrite_rules,
            true,
        );
        let column = |name: &str, column: &str, representation| Column {
            name: name.to_owned(),
            column: column.to_owned(),
            representation,
        };
        // Each source that the contract describes, by its declaration.
        let mut described = Vec::new();
        let (checked, sql, premises) = match &outcome {
            Outcome::EmissionOutcome(found) => {
                let Some(artifact) = &found.artifact else {
                    return Err(found.clone());
                };
                let artifact = artifact.base().ok_or_else(lost)?;
                let request = &artifact.request;
                for source in &request.sources {
                    let columns = (source.fields.iter())
                        .map(|f| {
                            Some(column(
                                &f.name,
                                &f.column,
                                retained_json(&f.representation)?,
                            ))
                        })
                        .collect::<Option<_>>();
                    let selector = retained_json(&source.selector).ok_or_else(lost)?;
                    let columns = columns.ok_or_else(lost)?;
                    let table = Table::new(&selector, &source.namespace, &source.name, columns);
                    let owner = source.owner.as_project().ok_or_else(lost)?;
                    described.push((owner, table.ok_or_else(lost)?));
                }
                let sql = &artifact.rendered.sql;
                (&request.verification, sql, &request.premises)
            }
            Outcome::DuckDBEmission(found, _) => {
                let artifact = found.artifact.as_ref().ok_or_else(lost)?;
                let contract = &artifact.contract;
                for source in &contract.sources {
                    let columns = (source.fields.iter())
                        .map(|f| column(&f.name, &f.column, f.representation.clone()))
                        .collect();
                    let table =
                        Table::new(&source.selector, &source.namespace, &source.name, columns);
                    described.push((&source.owner, table.ok_or_else(lost)?));
                }
                (&artifact.checked, &artifact.sql, &contract.premises)
            }
            Outcome::Warehouse(_) => return Err(lost()),
            Outcome::SQLiteEmission(found) => {
                let artifact = found.artifact.as_ref().ok_or_else(lost)?;
                let contract = &artifact.contract;
                for source in &contract.sources {
                    let columns = (source.fields.iter())
                        .map(|f| column(&f.name, &f.column, f.representation.clone()))
                        .collect();
                    let table =
                        Table::new(&source.selector, &source.namespace, &source.name, columns);
                    described.push((&source.owner, table.ok_or_else(lost)?));
                }
                (&artifact.checked, &artifact.sql, &contract.premises)
            }
        };
        let described: Vec<_> = (described.into_iter())
            .map(|(owner, table)| (owner, Arc::new(table)))
            .collect();
        let ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) = &checked.plan else {
            return Err(lost());
        };
        // One DuckDB stage numbers its relations by the reads of a JOIN, where each input has its
        // own.
        let chained = match &outcome {
            Outcome::DuckDBEmission(found, ast) => (found.artifact.as_ref())
                .and_then(|artifact| _Values::written(ast, plan, &artifact.ast).chain),
            _ => None,
        };
        let bindings: Vec<_> = match &chained {
            Some(chain) => chain.iter().map(|(_, binding, _)| binding).collect(),
            None => plan.sources.iter().collect(),
        };
        let table = |binding: &Arc<ProjectSQLSourceBinding>| {
            let declared = binding.source.owner();
            let (_, table) = (described.iter()).find(|(owner, _)| Arc::ptr_eq(owner, &declared))?;
            Some(table.clone())
        };
        let lead = leading_source(plan).and_then(table);
        let (sql, premises) = (sql.clone(), premises.clone());
        let sources = bindings.into_iter().map(table);
        let sources = sources.collect::<Option<_>>().ok_or_else(lost)?;
        Ok(Read {
            sql: String::from_utf8(sql).map_err(|_| lost())?,
            sources,
            lead,
            premises,
            outcome,
        })
    }

    /// The rule at `at` with its statements, or its failure document.
    pub(super) fn compiled(&self, at: usize) -> Emitted<ProjectCheck> {
        let (count, rows) = self
            .statements(at)
            .map_err(|found| self.refusal(&self.reads_of(at), &found))?;
        let ProjectRule {
            module,
            rule,
            source,
            ..
        } = self.rules[at];
        let subject = source.as_ref().and_then(|(module, name)| {
            (rows.sources.iter()).find(|table| table.module == *module && table.source == *name)
        });
        let columns = subject.map_or_else(Vec::new, |table| {
            (rule.fields.iter())
                .filter_map(|field| table.columns.iter().find(|column| column.name == *field))
                .map(|column| column.column.clone())
                .collect()
        });
        let relation = subject.map(|table| (table.namespace.clone(), table.name.clone()));
        let statement = |statement: Statement, rows: bool| match statement.outcome {
            Some(outcome) => ProjectCheckStatement::Query {
                outcome,
                tables: statement.sources,
            },
            None => {
                let alone = statement.sources.len() == 1;
                let tables = statement.sources.into_iter().enumerate();
                let reads = tables.map(|(place, table)| {
                    let columns = (table.columns.iter().enumerate())
                        .filter(|(_, column)| {
                            reads_column(rule, (place, alone), &column.name, rows)
                        })
                        .map(|(ordinal, _)| ordinal)
                        .collect();
                    (table, columns)
                });
                ProjectCheckStatement::Fixed(statement.sql, reads.collect())
            }
        };
        Ok(ProjectCheck {
            module: module.clone(),
            name: rule.name.clone(),
            kind: rule.kind.value(),
            source: (source.clone()).unwrap_or_else(|| (module.clone(), rule.subject.clone())),
            relation,
            columns,
            count: statement(count, false),
            rows: statement(rows, true),
        })
    }

    /// What an attempt of a server's route opens with: the emission of a query of the first rule,
    /// and the sources of `tables` that this query does not read.
    pub(super) fn carrier(&self, tables: &[Arc<Table>]) -> Emitted<Carrier> {
        let lost = || self.blocked(0, "PIE-B1008", SHAPE_MISMATCH);
        let batch = (self.batches.iter()).find(|batch| batch.rules.contains_key(&0));
        let batch = batch.ok_or_else(lost)?;
        let (context, name) = match &batch.rules[&0] {
            Queries::General { count, .. } => (batch.context.as_ref().ok(), Some(count)),
            Queries::Fixed(reads) => (batch.fixed.as_ref(), reads.first()),
        };
        let (context, name) = (context.ok_or_else(lost)?, name.ok_or_else(lost)?);
        let owner = context.owner(self.rules[0].position, name);
        let owner = owner.ok_or_else(lost)?;
        let emitted = |context: &_EmissionContext| {
            let outcome = _emit_owner_at(
                EMIT_OWNER_FRAMES,
                context,
                owner,
                self.dialect,
                ProjectSQLLiteralPolicy::PreserveLiterals,
                self.rewrite_rules,
                true,
            );
            let Outcome::EmissionOutcome(emitted) = &outcome else {
                return Err(lost());
            };
            match (emitted.artifact.as_deref()).and_then(|artifact| artifact.base()) {
                Some(artifact) => Ok((outcome.clone(), artifact.request.clone())),
                None => Err(emitted.clone()),
            }
        };
        let (query, request) = emitted(context)?;
        let mut context = context.clone();
        let sources = (tables.iter()).map(|table| (table.module.clone(), table.source.clone()));
        context.also_read = sources.collect();
        let (_, whole) = emitted(&context)?;
        let read = |source: &BoundSource| {
            (request.sources.iter()).any(|own| own.selector == source.selector)
        };
        let others = (whole.sources.iter()).filter(|source| !read(source));
        Ok(Carrier {
            query,
            others: others.cloned().collect(),
        })
    }

    /// One member of `checks`: the rule at `at` and its statements, and how the selected table or
    /// query relies on it.
    fn check(&self, at: usize, roles: &[PremiseRole]) -> Emitted<Value> {
        let (sql, rows) = self.statements(at)?;
        let ProjectRule { rule, source, .. } = self.rules[at];
        let texts =
            |items: &[String]| Value::Array(items.iter().map(|item| string(item)).collect());
        let sources = |statement: &Statement| {
            Value::Array(
                statement
                    .sources
                    .iter()
                    .map(|table| table.value())
                    .collect(),
            )
        };
        let subject = source.as_ref().and_then(|(module, name)| {
            (rows.sources.iter()).find(|table| table.module == *module && table.source == *name)
        });
        let roles = roles.iter().map(|role| string(role.value())).collect();
        Ok(object(vec![
            ("name", string(&rule.name)),
            ("kind", string(rule.kind.value())),
            (
                "form",
                rule.form
                    .map_or(Value::Null, |form| string(CheckForm::value(form))),
            ),
            ("source", string(&rule.subject)),
            (
                "relation",
                subject.map_or(Value::Null, |table| table.relation()),
            ),
            ("fields", texts(&rule.fields)),
            ("roles", Value::Array(roles)),
            ("sql", string(&sql.sql)),
            ("sources", sources(&sql)),
            ("rows_sql", string(&rows.sql)),
            ("rows_sources", sources(&rows)),
        ]))
    }

    /// The document `pietto.check-emission.v1` of `owner`, whose statements hold the SQL of the
    /// relations at `read`.
    fn document(&self, read: &HashSet<Span>, owner: Value, checks: Vec<Value>) -> Emitted<Vec<u8>> {
        let own = self.listed(read, &self.context.diagnostics);
        let document = object(vec![
            ("format", string(FORMAT)),
            ("status", string(VERIFIED)),
            ("mode", string("project")),
            ("dialect", string(self.dialect)),
            ("owner", owner),
            ("checks", Value::Array(checks)),
            (
                "diagnostics",
                Value::Array(own.iter().map(|item| diagnostic_value(item)).collect()),
            ),
        ]);
        // A path that is not UTF-8 is the only text of the document without an encoding. One of a
        // warning that the document does not list rejects it too.
        let unnamed = self.context.unnamed.first();
        let mut paths = (self.context.diagnostics.iter()).map(|item| &item.location.path);
        let named = paths.all(|path| path.as_ref().is_none_or(_utf8));
        let data = canonical(&document).ok().filter(|_| named);
        let data = data.ok_or_else(|| {
            let errors: Vec<_> = unnamed.map(_unnamed_path).into_iter().collect();
            _emission_failure("INPUT_REJECTED", &[], &errors)
        })?;
        Ok([data.as_slice(), b"\n"].concat())
    }
}

#[cfg(test)]
mod tests {
    use pietto_ast::ast_nodes::NameExpr;
    use pyvalue::json_read::{Hooks, loads};

    use super::*;

    const HINT: &str = "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ ";

    /// `lines`, an Int of 1 to 5, a Text and a Float, and their parent `orders`.
    fn tables(dialect: &str) -> Vec<Arc<Table>> {
        let (int, text, float) = match dialect {
            "postgres" => ("pg_int8", "pg_text", "pg_float8"),
            "mysql" => ("my_bigint", "my_varchar", "my_double"),
            "duckdb" => ("arrow_int64", "arrow_string", "arrow_float64"),
            _ => ("sqlite_integer", "sqlite_text", "sqlite_real"),
        };
        let field = |name: &str, column: &str, storage: &str, domain: &str| {
            format!(
                r#"{{"name":"{name}","column":"{column}","representation":{{"storage":{{"kind":"{storage}","length":40}},"domain":{{{domain}}}}}}}"#
            )
        };
        let words = r#""kind":"text","max_characters":20"#;
        let finite = r#""kind":"finite_float""#;
        let source = |name: &str, relation: &str, fields: &[String]| {
            let text = format!(
                r#"{{"selector":{{"module":"m.pietto","name":"{name}"}},"relation":{{"namespace":"app","name":"{relation}"}},"fields":[{}]}}"#,
                fields.join(",")
            );
            let source = loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON");
            Arc::new(Table::of(&source).expect("a source"))
        };
        vec![
            source(
                "lines",
                "lines",
                &[
                    field("n", "n", int, r#""kind":"int_range","min":"1","max":"5""#),
                    field("code", "co\\\"`de", text, words),
                    field("weight", "weight", float, finite),
                ],
            ),
            source(
                "orders",
                "orders",
                &[
                    field("weight", "weight", float, finite),
                    field("code", "code", text, words),
                ],
            ),
        ]
    }

    fn rule(kind: RuleKind, fields: &[&str], coverage: Option<Coverage>) -> DataRule {
        let mut ast = Ast::new();
        let name = NameExpr {
            span: pietto_ast::ast_nodes::Span {
                path: None,
                line: 1,
                column: 1,
                end_line: 1,
                end_column: 2,
                occurrence: 0,
            },
            name: "x".to_owned(),
        };
        DataRule {
            kind,
            name: "r".to_owned(),
            subject: "lines".to_owned(),
            fields: fields.iter().map(|&field| field.to_owned()).collect(),
            form: coverage.is_some().then_some(CheckForm::References),
            coverage,
            declaration: ast.push(name).raw(),
        }
    }

    /// A coverage by a parent without a key, and by one that declares `code` or `weight` as one.
    fn rules() -> [DataRule; 5] {
        let pair = |child: &str, parent: &str| (child.to_owned(), parent.to_owned());
        let covered = |keyed| {
            let coverage = Coverage {
                relationship: "LineOrder".to_owned(),
                parent: "orders".to_owned(),
                fields: vec![pair("code", "code"), pair("weight", "weight")],
                guarded: vec!["code".to_owned()],
                keyed,
            };
            rule(RuleKind::Check, &["code", "weight"], Some(coverage))
        };
        [
            rule(RuleKind::NotNull, &["code"], None),
            rule(RuleKind::Unique, &["code", "weight"], None),
            rule(RuleKind::Domain, &["n"], None),
            covered(false),
            covered(true),
        ]
    }

    fn written(dialect: &str, rule: &DataRule) -> (String, String) {
        let tables = tables(dialect);
        let used = if rule.coverage.is_some() { 2 } else { 1 };
        let shape = Shape {
            dialect,
            tables: &tables[..used],
        };
        shape.statements(rule).expect("a fixed shape")
    }

    #[test]
    fn each_fixed_statement_names_its_columns_and_compares_by_code_point_and_value() {
        let postgres = [
            r#"FROM "app"."lines" AS "s" WHERE "s"."co""`de" IS NULL"#,
            r#"FROM "app"."lines" AS "s" WHERE "s"."co""`de" IS NOT NULL AND "s"."weight" IS NOT NULL GROUP BY "s"."co""`de" COLLATE "C", "s"."weight" HAVING COUNT(*) > 1"#,
            r#"FROM "app"."lines" AS "s" WHERE "s"."n" IS NOT NULL AND ("s"."n" < 1 OR "s"."n" > 5)"#,
            r#"FROM "app"."lines" AS "s" WHERE "s"."co""`de" IS NOT NULL AND NOT EXISTS (SELECT 1 FROM "app"."orders" AS "q" WHERE "q"."code" COLLATE "C" = "s"."co""`de" COLLATE "C" AND "q"."weight" = "s"."weight")"#,
        ];
        let mysql = [
            r#"FROM `app`.`lines` AS `s` WHERE `s`.`co"``de` IS NULL"#,
            r#"FROM `app`.`lines` AS `s` WHERE `s`.`co"``de` IS NOT NULL AND `s`.`weight` IS NOT NULL GROUP BY `s`.`co"``de` COLLATE utf8mb4_0900_bin, CASE WHEN `s`.`weight` = 0 THEN 0e0 ELSE `s`.`weight` END HAVING COUNT(*) > 1"#,
            r#"FROM `app`.`lines` AS `s` WHERE `s`.`n` IS NOT NULL AND (`s`.`n` < 1 OR `s`.`n` > 5)"#,
            r#"FROM `app`.`lines` AS `s` WHERE `s`.`co"``de` IS NOT NULL AND NOT EXISTS (SELECT 1 FROM `app`.`orders` AS `q` WHERE `q`.`code` COLLATE utf8mb4_0900_bin = `s`.`co"``de` COLLATE utf8mb4_0900_bin AND CASE WHEN `q`.`weight` = 0 THEN 0e0 ELSE `q`.`weight` END = CASE WHEN `s`.`weight` = 0 THEN 0e0 ELSE `s`.`weight` END)"#,
        ];
        let duckdb = [
            r#"FROM temp.main."pietto_arrow_0" AS "s" WHERE "s"."c1" IS NULL"#,
            r#"FROM temp.main."pietto_arrow_0" AS "s" WHERE "s"."c1" IS NOT NULL AND "s"."c2" IS NOT NULL GROUP BY "s"."c1", "s"."c2" + 0e0 HAVING COUNT(*) > 1"#,
            r#"FROM temp.main."pietto_arrow_0" AS "s" WHERE "s"."c0" IS NOT NULL AND ("s"."c0" < 1 OR "s"."c0" > 5)"#,
            r#"FROM temp.main."pietto_arrow_0" AS "s" WHERE "s"."c1" IS NOT NULL AND NOT EXISTS (SELECT 1 FROM temp.main."pietto_arrow_1" AS "q" WHERE "q"."c4" = "s"."c1" AND "q"."c3" + 0e0 = "s"."c2" + 0e0)"#,
        ];
        let sqlite = [
            r#"FROM `app`.`lines` AS `s` WHERE `s`.`co"``de` IS NULL"#,
            r#"FROM `app`.`lines` AS `s` WHERE `s`.`co"``de` IS NOT NULL AND `s`.`weight` IS NOT NULL GROUP BY `s`.`co"``de` COLLATE BINARY, `s`.`weight` HAVING COUNT(*) > 1"#,
            r#"FROM `app`.`lines` AS `s` WHERE `s`.`n` IS NOT NULL AND (TYPEOF(`s`.`n`) <> 'integer' OR `s`.`n` < 1 OR `s`.`n` > 5)"#,
            r#"FROM `app`.`lines` AS `s` WHERE `s`.`co"``de` IS NOT NULL AND CASE WHEN (`s`.`co"``de` COLLATE BINARY, `s`.`weight`) IN (SELECT `q`.`code`, `q`.`weight` FROM `app`.`orders` AS `q`) THEN 0 ELSE 1 END"#,
        ];
        // Only SQLite has another text where the parent has a key.
        let keyed = r#"FROM `app`.`lines` AS `s` LEFT JOIN `app`.`orders` AS `q` ON `q`.`code` COLLATE BINARY = +`s`.`co"``de` COLLATE BINARY AND `q`.`weight` = +`s`.`weight` WHERE `s`.`co"``de` IS NOT NULL AND `q`.`code` IS NULL"#;
        for (dialect, mark, hint, tails) in [
            ("postgres", '"', "", postgres),
            ("mysql", '`', HINT, mysql),
            ("duckdb", '"', "", duckdb),
            ("sqlite", '`', "", sqlite),
        ] {
            let last = if dialect == "sqlite" { keyed } else { tails[3] };
            for (rule, tail) in rules().iter().zip(tails.into_iter().chain([last])) {
                let (count, rows) = written(dialect, rule);
                let q = mark;
                let head = format!("SELECT {hint}COUNT(*) AS {q}violations{q} ");
                if rule.kind == RuleKind::Unique {
                    // MySQL sorts the keys, which may be as many as the rows.
                    let sorted = if hint.is_empty() {
                        ""
                    } else {
                        "SQL_BIG_RESULT "
                    };
                    let inner = format!("(SELECT {sorted}1 AS {q}one{q} {tail}) AS {q}d{q}");
                    assert_eq!(count, format!("{head}FROM {inner}"));
                    let select = format!("SELECT {hint}{sorted}{q}s{q}.");
                    assert!(rows.starts_with(&select), "{rows}");
                    // One zero, and on SQLite a text of the column as it is.
                    let weight = match dialect {
                        "postgres" => r#""s"."weight" + 0e0"#,
                        "duckdb" => r#""s"."c2" + 0e0"#,
                        _ => "CASE WHEN `s`.`weight` = 0 THEN 0e0 ELSE `s`.`weight` END",
                    };
                    let outputs =
                        format!(", {weight} AS {q}weight{q}, COUNT(*) AS {q}rows{q} {tail}");
                    assert!(rows.ends_with(&outputs), "{rows}");
                } else {
                    assert_eq!(count, format!("{head}{tail}"));
                    let outputs = format!(" AS {q}weight{q} {tail}");
                    assert!(rows.ends_with(&outputs), "{rows}");
                }
            }
        }
    }

    #[test]
    fn mysql_tests_a_date_for_null_so_that_the_zero_date_is_a_value() {
        let table = |storage: &str| {
            let text = format!(
                r#"{{"selector":{{"module":"m.pietto","name":"days"}},"relation":{{"namespace":"app","name":"days"}},"fields":[{{"name":"day","column":"day","representation":{{"storage":{{"kind":"{storage}"}},"domain":{{"kind":"civil"}}}}}}]}}"#
            );
            let source = loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON");
            Arc::new(Table::of(&source).expect("a source"))
        };
        let rule = rule(RuleKind::NotNull, &["day"], None);
        for (dialect, storage, test) in [
            ("mysql", "my_date", "<=> NULL"),
            ("mysql", "my_datetime", "<=> NULL"),
            ("mysql", "my_timestamp", "<=> NULL"),
            ("mysql", "my_bigint", "IS NULL"),
            ("postgres", "pg_date", "IS NULL"),
        ] {
            let tables = [table(storage)];
            let shape = Shape {
                dialect,
                tables: &tables,
            };
            let (count, rows) = shape.statements(&rule).expect("a fixed shape");
            assert!(count.ends_with(&format!(" {test}")) && rows.ends_with(&format!(" {test}")));
            let holds = |sql: &str, rows: &str| {
                project_check_verification::holds(dialect, &rule, &tables, sql, rows)
            };
            assert!(holds(&count, &rows), "{count}");
            let other = if test == "IS NULL" {
                "<=> NULL"
            } else {
                "IS NULL"
            };
            assert!(!holds(
                &count.replace(test, other),
                &rows.replace(test, other)
            ));
        }
    }

    #[test]
    fn the_verifier_takes_the_written_statements_and_no_other() {
        for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
            let tables = tables(dialect);
            for rule in rules() {
                let used = if rule.coverage.is_some() { 2 } else { 1 };
                let holds = |sql: &str, rows: &str| {
                    project_check_verification::holds(dialect, &rule, &tables[..used], sql, rows)
                };
                let (count, rows) = written(dialect, &rule);
                assert!(holds(&count, &rows), "{dialect} {:?}", rule.kind);
                assert!(!holds(&rows, &count));
                let mut refused = 0;
                for (from, to) in [
                    // A lost collation, a lost guard, a lost NULL test.
                    (" COLLATE \"C\"", ""),
                    (" COLLATE utf8mb4_0900_bin", ""),
                    (" COLLATE BINARY", ""),
                    ("IS NOT NULL AND NOT EXISTS", "IS NOT NULL OR NOT EXISTS"),
                    (" LEFT JOIN ", " JOIN "),
                    (" AND `q`.`weight` = +`s`.`weight`", ""),
                    ("`q`.`code` IS NULL", "`s`.`weight` IS NULL"),
                    (" = +", " = "),
                    (" THEN 0 ELSE 1 END", " THEN 1 ELSE 0 END"),
                    (" THEN 0 ELSE 1 END", " THEN 0 END"),
                    (" IS NOT NULL AND ", " IS NULL AND "),
                    (" SQL_BIG_RESULT", ""),
                    (" IS NULL", " IS NOT NULL"),
                    // Another column, relation, domain or key.
                    ("weight", "code"),
                    ("\"c1\"", "\"c2\""),
                    ("lines", "orders"),
                    ("orders", "lines"),
                    ("pietto_arrow_1", "pietto_arrow_0"),
                    ("< 1", "< 2"),
                    ("> 5", ">= 5"),
                    ("HAVING COUNT(*) > 1", "HAVING COUNT(*) > 2"),
                    ("= 0 THEN 0e0", "= 0 THEN -0e0"),
                    (" + 0e0", ""),
                    // The switches of a MySQL statement, and a comment or a statement after it.
                    (HINT, ""),
                    ("firstmatch=on", "firstmatch=off"),
                    ("SELECT ", "SELECT DISTINCT "),
                    ("NOT EXISTS", "/* NOT */ EXISTS"),
                ] {
                    for (sql, rows_sql) in [
                        (count.replacen(from, to, 1), rows.clone()),
                        (count.clone(), rows.replacen(from, to, 1)),
                    ] {
                        if sql != count || rows_sql != rows {
                            assert!(!holds(&sql, &rows_sql), "{dialect}\n{sql}\n{rows_sql}");
                            refused += 1;
                        }
                    }
                }
                assert!(refused > 0);
                assert!(!holds(&format!("{count} -- x"), &rows));
                assert!(!holds(&format!("{count}; DROP TABLE t"), &rows));
            }
        }
    }

    /// A SQLite file keeps one `Decimal` as one value only in one storage at one scale.
    #[test]
    fn a_reference_between_two_sqlite_decimals_keeps_the_parent_as_it_is() {
        let table = |name: &str, storage: &str, scale: i64| {
            let text = format!(
                r#"{{"selector":{{"module":"m.pietto","name":"{name}"}},"relation":{{"namespace":"app","name":"{name}"}},"fields":[{{"name":"v","column":"v","representation":{{"storage":{{"kind":"sqlite_decimal_{storage}"}},"domain":{{"kind":"decimal","precision":9,"scale":{scale}}}}}}}]}}"#
            );
            let source = loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON");
            Arc::new(Table::of(&source).expect("a source"))
        };
        // A field, or two of one parent with a key.
        let rule = |fields: usize| {
            let coverage = Coverage {
                relationship: "Same".to_owned(),
                parent: "orders".to_owned(),
                fields: vec![("v".to_owned(), "v".to_owned()); fields],
                guarded: vec!["v".to_owned()],
                keyed: true,
            };
            rule(RuleKind::Check, &["v"], Some(coverage))
        };
        let among = |value: &str, whole: &str| {
            format!("({value}) IN (SELECT `q`.`v` FROM `app`.`orders` AS `q`){whole}")
        };
        let text = "CAST(REPLACE(`s`.`v`, '.', '') AS INTEGER)";
        let of = |value: &str| (value.to_owned(), String::new());
        let tested =
            |value: &str, units: &str| (value.to_owned(), format!(" AND {units} % 100 = 0"));
        for (child, parent, (value, whole)) in [
            (("integer", 2), ("integer", 2), of("`s`.`v`")),
            // The text of one column may have another collation than that of the other.
            (("text", 2), ("text", 2), of("`s`.`v` COLLATE BINARY")),
            (("integer", 2), ("integer", 3), of("(`s`.`v` * 10)")),
            (("text", 2), ("integer", 2), of(text)),
            (
                ("text", 2),
                ("integer", 0),
                tested(&format!("({text} / 100)"), text),
            ),
            (
                ("text", 2),
                ("real", 3),
                of(&format!("CAST(({text} * 10) AS REAL) / 1000.0")),
            ),
            (
                ("integer", 2),
                ("text", 2),
                of(
                    "(SUBSTR('-', 1, `s`.`v` < 0) || ABS(`s`.`v` / 100) || '.' || \
                    SUBSTR(ABS(`s`.`v` % 100) + 100, 2)) COLLATE BINARY",
                ),
            ),
            (
                ("integer", 2),
                ("text", 0),
                tested("(CAST((`s`.`v` / 100) AS TEXT)) COLLATE BINARY", "`s`.`v`"),
            ),
        ] {
            let test = among(&value, &whole);
            let tables = [
                table("lines", child.0, child.1),
                table("orders", parent.0, parent.1),
            ];
            let shape = Shape {
                dialect: "sqlite",
                tables: &tables,
            };
            let joined = format!("`q`.`v` = +{value}{whole}");
            let join = format!("LEFT JOIN `app`.`orders` AS `q` ON {joined} AND {joined}");
            for (fields, tail) in [
                (
                    1,
                    format!("WHERE `s`.`v` IS NOT NULL AND CASE WHEN {test} THEN 0 ELSE 1 END"),
                ),
                (
                    2,
                    format!("{join} WHERE `s`.`v` IS NOT NULL AND `q`.`v` IS NULL"),
                ),
            ] {
                let rule = rule(fields);
                let (count, rows) = shape.statements(&rule).expect("a fixed shape");
                let tail = format!(" FROM `app`.`lines` AS `s` {tail}");
                assert!(count.ends_with(&tail) && rows.ends_with(&tail), "{count}");
                let holds = |sql: &str, rows: &str| {
                    project_check_verification::holds("sqlite", &rule, &tables, sql, rows)
                };
                assert!(holds(&count, &rows), "{count}");
                let whole = format!("{value}{whole}");
                for other in ["`s`.`v`", "`s`.`v` * 100", "(`s`.`v` / 100)"] {
                    let [sql, listed] = [&count, &rows].map(|sql| {
                        let one = sql.replace(&test, &among(other, ""));
                        one.replace(&joined, &format!("`q`.`v` = +{other}"))
                    });
                    assert_eq!(holds(&sql, &listed), other == whole, "{sql}");
                }
            }
        }
    }

    /// PostgreSQL compares a `char(n)` with a `varchar` as two of the first, whatever spaces end
    /// them. It shows one with the spaces that fill it.
    #[test]
    fn a_char_beside_another_text_is_compared_and_shown_as_its_value() {
        let table = |name: &str, kind: &str| {
            let text = format!(
                r#"{{"selector":{{"module":"m.pietto","name":"{name}"}},"relation":{{"namespace":"app","name":"{name}"}},"fields":[{{"name":"v","column":"v","representation":{{"storage":{{"kind":"{kind}","length":9}},"domain":{{"kind":"text","max_characters":5}}}}}}]}}"#
            );
            let source = loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON");
            Arc::new(Table::of(&source).expect("a source"))
        };
        let covered = Coverage {
            relationship: "Same".to_owned(),
            parent: "orders".to_owned(),
            fields: vec![("v".to_owned(), "v".to_owned())],
            guarded: vec!["v".to_owned()],
            keyed: false,
        };
        let references = rule(RuleKind::Check, &["v"], Some(covered));
        let cast = |alias: &str| format!(r#"CAST("{alias}"."v" AS pg_catalog.text)"#);
        let bare = |alias: &str| format!(r#""{alias}"."v""#);
        let kinds = ["pg_char", "pg_varchar", "pg_text"];
        for (child, parent) in kinds
            .iter()
            .flat_map(|c| kinds.iter().map(move |p| (*c, *p)))
        {
            let tables = [table("lines", child), table("orders", parent)];
            let written = |rule: &DataRule, used: usize| {
                let shape = Shape {
                    dialect: "postgres",
                    tables: &tables[..used],
                };
                let (count, rows) = shape.statements(rule).expect("a fixed shape");
                let holds = |sql: &str, rows: &str| {
                    let used = &tables[..used];
                    project_check_verification::holds("postgres", rule, used, sql, rows)
                };
                assert!(holds(&count, &rows), "{count}\n{rows}");
                for (sql, other) in [(&count, &rows), (&rows, &count)] {
                    let forged = ["q", "s"].map(|side| sql.replace(&cast(side), &bare(side)));
                    for forged in forged.iter().filter(|forged| *forged != sql) {
                        let (sql, rows) = match std::ptr::eq(sql, &count) {
                            true => (forged, other),
                            false => (other, forged),
                        };
                        assert!(!holds(sql, rows), "{forged}");
                    }
                }
                (count, rows)
            };
            // The value of the parent, that of the child, and what a row shows.
            let side = |own: &str, other: &str, alias: &str| {
                if own == "pg_char" && other != own {
                    cast(alias)
                } else {
                    bare(alias)
                }
            };
            let (of, own) = (side(parent, child, "q"), side(child, parent, "s"));
            let shown = if child == "pg_char" {
                cast("s")
            } else {
                bare("s")
            };
            let lines = r#"FROM "app"."lines" AS "s" WHERE "s"."v" IS"#;
            let tail = format!(
                r#"{lines} NOT NULL AND NOT EXISTS (SELECT 1 FROM "app"."orders" AS "q" WHERE {of} COLLATE "C" = {own} COLLATE "C")"#
            );
            let count = r#"SELECT COUNT(*) AS "violations""#;
            let rows = format!(r#"SELECT {shown} AS "v""#);
            let of_rows = |tail: &str| (format!("{count} {tail}"), format!("{rows} {tail}"));
            assert_eq!(written(&references, 2), of_rows(&tail));
            // A test for NULL, a length and a group say the same of the column itself, which an
            // index or a NOT NULL of the table can serve.
            let absent = rule(RuleKind::NotNull, &["v"], None);
            assert_eq!(written(&absent, 1), of_rows(&format!("{lines} NULL")));
            let domain = rule(RuleKind::Domain, &["v"], None);
            let longer = format!(r#"{lines} NOT NULL AND (CHAR_LENGTH("s"."v") > 5)"#);
            assert_eq!(written(&domain, 1), of_rows(&longer));
            let key = r#""s"."v" COLLATE "C""#;
            let groups = format!("{lines} NOT NULL GROUP BY {key} HAVING COUNT(*) > 1");
            let shown = match child {
                "pg_char" => format!("ANY_VALUE({shown})"),
                _ => key.to_owned(),
            };
            assert_eq!(
                written(&rule(RuleKind::Unique, &["v"], None), 1),
                (
                    format!(r#"{count} FROM (SELECT 1 AS "one" {groups}) AS "d""#),
                    format!(r#"SELECT {shown} AS "v", COUNT(*) AS "rows" {groups}"#),
                )
            );
        }
    }

    /// The statements of the declared collation of the Text column of `schema.lines`.
    fn collated(dialect: &str, schema: &str, declared: &str) -> (Arc<Table>, String, String) {
        let mut table = Arc::into_inner(tables(dialect).swap_remove(0)).expect("its only owner");
        table.namespace = schema.to_owned();
        let text = format!(
            r#"{{"storage":{{"kind":"pg_text"}},"domain":{{"kind":"text","collation":"{declared}"}}}}"#
        );
        table.columns[1].representation =
            loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON");
        let (count, rows) = collation_statements(dialect, &table, "code").expect("a premise");
        (Arc::new(table), count, rows)
    }

    #[test]
    fn a_declared_collation_is_compared_with_the_catalog_s() {
        let (_, count, rows) = collated("postgres", "it's", "en_US.utf8");
        assert!(count.starts_with(r#"SELECT pg_catalog.count(*) AS "violations" FROM (SELECT 1 AS "one") AS "d" WHERE NOT EXISTS (SELECT 1 FROM (WITH "#));
        assert!(count.contains(
            r#"a.attrelid OPERATOR(pg_catalog.=) '"it''s"."lines"'::pg_catalog.regclass AND "#
        ));
        let test = r#") AS "c" WHERE "c"."attname" OPERATOR(pg_catalog.=) 'co"`de' AND "c"."collname" OPERATOR(pg_catalog.=) 'en_US.utf8')"#;
        assert!(count.ends_with(test), "{count}");
        let head = r#"SELECT 'co"`de' AS "column", 'en_US.utf8' AS "collation" FROM (SELECT 1 "#;
        assert!(rows.starts_with(head) && rows.ends_with(test), "{rows}");

        let (_, count, rows) = collated("mysql", "it's", "utf8mb4_0900_ai_ci");
        let columns = "SELECT COLUMN_NAME,COLLATION_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA='it''s' AND TABLE_NAME='lines' AND COLLATION_NAME IS NOT NULL ORDER BY ORDINAL_POSITION";
        let tail = format!(
            "FROM (SELECT 1 AS `one`) AS `d` WHERE NOT EXISTS (SELECT 1 FROM ({columns}) AS `c` WHERE `c`.`COLUMN_NAME` = 'co\"`de' AND `c`.`COLLATION_NAME` = 'utf8mb4_0900_ai_ci')"
        );
        assert_eq!(
            count,
            format!("SELECT {HINT}COUNT(*) AS `violations` {tail}")
        );
        let head = "'co\"`de' AS `column`, 'utf8mb4_0900_ai_ci' AS `collation`";
        assert_eq!(rows, format!("SELECT {HINT}{head} {tail}"));

        for dialect in ["duckdb", "sqlite"] {
            assert!(collation_statements(dialect, &tables(dialect)[0], "code").is_none());
        }
    }

    #[test]
    fn the_verifier_takes_the_written_collation_statements_and_no_other() {
        for (dialect, declared) in [("postgres", "en_US.utf8"), ("mysql", "utf8mb4_0900_ai_ci")] {
            for schema in ["app", "it's", "a\\b"] {
                let (table, count, rows) = collated(dialect, schema, declared);
                let holds = |sql: &str, rows: &str| {
                    project_check_verification::holds_collation(dialect, &table, "code", sql, rows)
                };
                assert!(holds(&count, &rows), "{dialect} {schema}\n{count}");
                assert!(!holds(&rows, &count));
                for (from, to) in [
                    ("NOT EXISTS", "EXISTS"),
                    (declared, "C"),
                    ("`de' AND", "`dE' AND"),
                    ("lines", "orders"),
                    ("c.collisdeterministic", "true"),
                    ("COLLATION_NAME IS NOT NULL", "TRUE"),
                    ("SELECT 1 AS", "SELECT 2 AS"),
                ] {
                    let forged = |sql: &str| sql.replacen(from, to, 1);
                    if count.contains(from) {
                        assert!(!holds(&forged(&count), &rows), "{dialect} {from}");
                        assert!(!holds(&count, &forged(&rows)), "{dialect} {from}");
                    }
                }
                assert!(!holds(&format!("{count} -- x"), &rows));
            }
        }
    }

    #[test]
    fn a_rule_with_no_fixed_statement_has_none() {
        let json = PyStr::from(
            r#"{"storage":{"kind":"arrow_json_utf8"},"domain":{"kind":"json"}}"#.to_owned(),
        );
        let column = Column {
            name: "j".to_owned(),
            column: "j".to_owned(),
            representation: loads(&json, &mut Hooks::default()).expect("JSON"),
        };
        assert_eq!(column.domain("f"), Domain::NotAdmitted);
        let tables = [Arc::new(Table {
            module: PyStr::from("m.pietto"),
            source: "lines".to_owned(),
            namespace: "arrow".to_owned(),
            name: "lines".to_owned(),
            columns: vec![column],
        })];
        let shape = Shape {
            dialect: "duckdb",
            tables: &tables,
        };
        assert!(
            shape
                .statements(&rule(RuleKind::Domain, &["j"], None))
                .is_none()
        );
        assert!(
            shape
                .statements(&rule(RuleKind::Unique, &["j"], None))
                .is_none()
        );
        assert!(
            shape
                .statements(&rule(RuleKind::Enum, &["j"], None))
                .is_none()
        );
    }
}
