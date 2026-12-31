//! Premise verification on the server routes: whether the catalog still has each column that a
//! statement reads, as the contract states it, and whether the stored data has the facts that the
//! statement relies on and its compiler could not prove. The premises come only from the verified
//! compiled request's `reliance` records (PL.61); the catalog proves them, and in the data mode a
//! scan tests what it leaves. Nothing is shared with `sqlite_file` and `duckdb_arrow`, which read
//! the data themselves.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::BTreeSet;
use std::collections::btree_map::{BTreeMap, Entry};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_drivers::Value as Native;
use pietto_emit::_project::project_catalog_storage::{ColumnType, enum_labels, stored_otherwise};
use pietto_emit::_project::project_check_emission::key_term;
use pietto_emit::_project::project_premise_proof::{
    KeyField, MYSQL_COLLATIONS_SQL, RelationFacts, RelationPremises,
};
use pietto_emit::_project::project_sql_emission_ast::OrCompiled;
use pietto_emit::_project::project_sql_emission_contract::{BoundField, BoundSource};
use pietto_emit::_project::project_sql_emission_enums as enums;
use pietto_emit::_project::project_sql_emission_rendering::MYSQL_PINS;
use pietto_emit::_project::project_sql_emission_rows::{
    char_field, field_realization, text_collation,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Record, Records, SchemaError, Value,
};
use pietto_results::_project::project_result_output::statement_read_columns;
use pietto_sql::sql::time_zones::postgres_zone;

use crate::_project::project_execution::{
    ExecutionError, ExecutionRequest, Verify, assured_sources, results_raised,
};
use crate::_project::project_execution_mysql::MySQLExecution;
use crate::_project::project_execution_mysql_context::{data_read, string};
use crate::_project::project_execution_mysql_native::{MySQLError, text};
use crate::_project::project_execution_postgres::{OwnerError, int};
use crate::_project::project_execution_source::{RetainedSourceRequirement, identifier};
use crate::_project::project_execution_template::schema_raised;
use crate::_project::project_postgres_source_assurance::{
    CatalogReply, Native as Tree, Node, QualifiedOwner, catalog_reply, parse_native,
};
use crate::_project::project_refinement_enumeration::output_binding;
use crate::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};

/// What the subject of a failed premise names, by its physical columns.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PremiseSubject {
    /// The relation itself.
    Relation,
    Field(String),
    Key(Vec<String>),
}

/// What of the data ended an attempt: physical names, never a value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FailedPremise {
    pub namespace: String,
    pub name: String,
    pub subject: PremiseSubject,
    /// How many rows (of a field) or key values (of a key) break it, when the data was read.
    pub count: Option<i64>,
    /// Of a field of another type, the type that the data has and the one that the contract states;
    /// `None` for that one where no contract can state the type.
    pub types: Option<(String, Option<String>)>,
    /// Of a view, a generated column or a type that the route does not read, why.
    pub view: Option<Box<RefusedView>>,
}
/// Why a route does not read a view, a generated column of a table or a type.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RefusedView {
    /// The function that it calls, or what it reads that is no table of the user.
    pub function: Option<String>,
    /// What the error text says in place of its code's explanation.
    pub explanation: Option<String>,
}
impl FailedPremise {
    #[must_use]
    pub fn new(namespace: &str, name: &str, subject: PremiseSubject) -> Self {
        Self {
            namespace: namespace.to_owned(),
            name: name.to_owned(),
            subject,
            count: None,
            types: None,
            view: None,
        }
    }

    /// What the error text says of a column whose type no contract can state; `cast` says whether a
    /// view that casts such a value is read.
    #[must_use]
    pub fn type_explanation(&self, cast: bool) -> Option<String> {
        let (PremiseSubject::Field(column), Some((found, _))) = (&self.subject, &self.types) else {
            return None;
        };
        let view = if cast {
            ", or read it through a view that casts it"
        } else {
            ""
        };
        Some(format!(
            "column {column} of {}.{} has the type {found}, which this query reads and no contract \
             storage describes: leave the column out of the query{view}",
            self.namespace, self.name
        ))
    }

    /// `type_explanation` of an enum whose labels a function of the user would make.
    #[must_use]
    pub fn enum_explanation(&self) -> Option<String> {
        let (PremiseSubject::Field(column), Some((found, _))) = (&self.subject, &self.types) else {
            return None;
        };
        Some(format!(
            "column {column} of {}.{} has the enum type {found}, which an extension brings, or for which \
             you made an implicit cast, a cast to text or json by a function, or a default operator class: \
             drop that cast or class, or leave the column out of the query",
            self.namespace, self.name
        ))
    }
}

fn key_subject(key: &[KeyField]) -> PremiseSubject {
    PremiseSubject::Key(key.iter().map(|field| field.column.clone()).collect())
}

/// The columns of each source of `request` that the rules of `check()` read, in the contract's
/// order, where its attempt runs them.
///
/// # Errors
/// `BINDING_AUTHORITY` for another binding than the request's; `EXECUTION_ARTIFACT` for a source
/// that no rule reads.
pub fn rule_reads(request: &ExecutionRequest) -> Result<Option<Vec<Vec<String>>>, Raised> {
    let binding = (request.output.as_ref()).map_or(Ok(None), |output| output_binding(output))?;
    let Some(rules) = (binding.as_ref())
        .map(|binding| &binding.template.rule_reads)
        .filter(|rules| !rules.is_empty())
    else {
        return Ok(None);
    };
    let reads = assured_sources(request).iter().map(|source| {
        let relation = (&source.namespace, &source.name);
        let (_, read) = (rules.iter()).find(|((space, name), _)| (space, name) == relation)?;
        let columns = source.fields.iter().map(|field| &field.column);
        Some(
            columns
                .filter(|column| read.contains(column))
                .cloned()
                .collect(),
        )
    });
    let reads: Option<Vec<_>> = reads.collect();
    reads
        .map(Some)
        .ok_or_else(|| ExecutionError::new("EXECUTION_ARTIFACT").into())
}

/// The columns of each source of `request` that its statement names, or the rules of `check()`.
///
/// # Errors
/// `EXECUTION_TARGET` for a request with a source and no output; [`rule_reads`]',
/// [`statement_read_columns`]'.
pub fn read_columns(request: &ExecutionRequest) -> Result<Vec<BTreeSet<String>>, Raised> {
    if request.artifact.fields().sources().is_empty() {
        return Ok(Vec::new());
    }
    if let Some(reads) = rule_reads(request)? {
        return Ok(reads.into_iter().map(BTreeSet::from_iter).collect());
    }
    let Some(output) = &request.output else {
        return Err(ExecutionError::new("EXECUTION_TARGET").into());
    };
    let named = statement_read_columns(output).map_err(results_raised)?;
    Ok(named.into_iter().map(BTreeSet::from_iter).collect())
}

/// The columns of each source that an attempt names: `reads` of [`read_columns`], among which are
/// those of each premise that it relies on, and the tokens of `requirements`.
pub fn named_columns(
    reads: &[BTreeSet<String>],
    requirements: &[Arc<RetainedSourceRequirement>],
) -> Vec<BTreeSet<String>> {
    let mut named = reads.to_vec();
    for requirement in requirements {
        let place = usize::try_from(requirement.source.position).ok();
        if let Some(named) = place.and_then(|place| named.get_mut(place)) {
            named.extend(requirement.token_columns.iter().cloned());
        }
    }
    named
}

/// Whether the type of `field`'s column is compared under every `verify`: neither a result nor a
/// filter shows that a Timestamp, an Instant, a UUID, a `char(n)` or one of MySQL's narrow integers,
/// which the statement casts, is another type, or that an `enum` sorts its labels otherwise.
fn always_typed(field: &BoundField, sql_type: &ColumnType) -> bool {
    field_realization(field).is_some_and(|r| {
        matches!(
            r.tag.as_str(),
            "Timestamp" | "Instant" | "UUID" | enums::TAG
        )
    }) || char_field(field).is_some()
        || matches!(sql_type, ColumnType::Postgres { oid: 1042, .. })
}

/// The first column of `source`, in the contract's order, that the statement reads and that its
/// relation's `columns`, each with its type and that type's SQL text, no longer have as the contract
/// states it, and the label of why. A trusted type is not looked at.
#[must_use]
pub fn stale_column(
    source: &BoundSource,
    read: &BTreeSet<String>,
    verify: Verify,
    columns: &[(String, ColumnType, String)],
) -> Option<(FailedPremise, &'static str)> {
    let mut fields = (source.fields.iter()).filter(|field| read.contains(&field.column));
    fields.find_map(|field| {
        let subject = PremiseSubject::Field(field.column.clone());
        let mut stale = FailedPremise::new(&source.namespace, &source.name, subject);
        let Some((_, sql_type, text)) = columns.iter().find(|(name, ..)| *name == field.column)
        else {
            return Some((stale, "COLUMN_MISSING"));
        };
        if verify == Verify::Trust && !always_typed(field, sql_type) {
            return None;
        }
        if let Some(stated) = stored_otherwise(field, sql_type) {
            stale.types = Some((text.clone(), Some(stated)));
            return Some((stale, "COLUMN_TYPE"));
        }
        let (found, stated) = (enum_labels(sql_type)?, enums::contracted(field)?);
        (found != stated).then(|| {
            let [found, stated] = enums::labels_shown(&found, &stated);
            stale.types = Some((found, Some(stated)));
            (stale, "ENUM_LABELS")
        })
    })
}

/// The premises an attempt of `artifact` relies on, by physical relation in the order of its first
/// compiled source: the columns that hold no NULL, then the keys, then the collations, each once.
///
/// # Errors
/// `EXECUTION_ARTIFACT` for an artifact that is not compiled; a record the reader cannot read.
pub fn relied_premises(artifact: &Artifact) -> Result<Vec<RelationPremises>, Raised> {
    let ArtifactFields::Compiled(artifact) = artifact.fields() else {
        return Err(ExecutionError::new("EXECUTION_ARTIFACT").into());
    };
    let records = &artifact.request.verification.completed.root.records;
    let mut premises: Vec<RelationPremises> = Vec::new();
    for bound in &artifact.request.sources {
        let OrCompiled::Compiled(declaration) = &bound.owner else {
            return Err(ExecutionError::new("EXECUTION_ARTIFACT").into());
        };
        let at = (premises.iter())
            .position(|p| p.namespace == bound.namespace && p.name == bound.name)
            .unwrap_or_else(|| {
                premises.push(RelationPremises {
                    namespace: bound.namespace.clone(),
                    name: bound.name.clone(),
                    non_null: Vec::new(),
                    keys: Vec::new(),
                    collations: Vec::new(),
                });
                premises.len() - 1
            });
        source_premises(records, &declaration.address, bound, &mut premises[at])
            .map_err(schema_raised)?;
    }
    premises.retain(|p| !(p.non_null.is_empty() && p.keys.is_empty() && p.collations.is_empty()));
    Ok(premises)
}

/// Add the `reliance` records of the sources of `declaration`, which the contract binds as `bound`,
/// in record order, to `premises`.
fn source_premises(
    records: &Records,
    declaration: &Address,
    bound: &BoundSource,
    premises: &mut RelationPremises,
) -> Result<(), SchemaError> {
    let declaration = Value::Address(declaration.clone());
    for reliance in records.of("reliance") {
        if *record(records, reliance.get("source")?)?.get("declaration")? != declaration {
            continue;
        }
        let subject = record(records, reliance.get("subject")?)?;
        match reliance.get("kind")? {
            Value::Str(kind) if kind == "non_null" => {
                let column = key_field(subject)?.column;
                if !premises.non_null.contains(&column) {
                    premises.non_null.push(column);
                }
            }
            Value::Str(kind) if kind == "unique" => {
                let ports =
                    (subject.get("fields")?.tuple()).ok_or(SchemaError::Python("TypeError"))?;
                let key = (ports.iter())
                    .map(|port| key_field(record(records, record(records, port)?.get("source")?)?))
                    .collect::<Result<Vec<_>, _>>()?;
                let columns = |key: &[KeyField]| -> BTreeSet<String> {
                    key.iter().map(|field| field.column.clone()).collect()
                };
                if !(premises.keys.iter()).any(|known| columns(known) == columns(&key)) {
                    premises.keys.push(key);
                }
            }
            Value::Str(kind) if kind == "collation" => {
                let column = key_field(subject)?.column;
                let name = (bound.fields.iter())
                    .filter(|field| field.column == column)
                    .find_map(|field| {
                        text_collation(&*field_realization(field)?).map(str::to_owned)
                    })
                    .ok_or(SchemaError::Python("KeyError"))?;
                let declared = (column, name);
                if !premises.collations.contains(&declared) {
                    premises.collations.push(declared);
                }
            }
            // The compiled verifier admits no other kind before a route can check it.
            _ => return Err(SchemaError::Python("ValueError")),
        }
    }
    Ok(())
}

/// The column and logical type of one `field` record.
fn key_field(field: &Record) -> Result<KeyField, SchemaError> {
    let (Value::Str(column), Some([Value::Str(type_name), ..])) =
        (field.get("column")?, field.get("logical")?.tuple())
    else {
        return Err(SchemaError::Python("TypeError"));
    };
    Ok(KeyField {
        column: column.clone(),
        type_name: type_name.clone(),
    })
}

fn record<'a>(records: &'a Records, value: &Value) -> Result<&'a Record, SchemaError> {
    (value.address())
        .and_then(|address| records.get(address))
        .map(AsRef::as_ref)
        .ok_or(SchemaError::Python("KeyError"))
}

/// What premise verification asks of a route's owner.
pub trait PremiseOwner {
    type Error: From<Raised> + Clone;
    const FAMILY: &'static str;
    /// What the database's catalog says of the relation of `premises`.
    ///
    /// # Errors
    /// The owner's catalog reads'.
    fn facts(&mut self, premises: &RelationPremises) -> Result<RelationFacts, Self::Error>;
    /// The rows of one data statement that `write` gives for the attempt's time left, on the
    /// attempt's connection, in its READ ONLY transaction, under its statement bound and counted
    /// under `max_bytes`.
    ///
    /// # Errors
    /// `write`'s, the owner's deadline, the driver's.
    fn scan(
        &mut self,
        write: &dyn Fn(f64) -> Result<String, Raised>,
    ) -> Result<Vec<Vec<Native>>, Self::Error>;
    /// Refuses a [`Self::scan`] of the relation of `premises` whose rows the statement may not see.
    ///
    /// # Errors
    /// The owner's.
    fn scans_once(&mut self, _premises: &RelationPremises) -> Result<(), Self::Error> {
        Ok(())
    }
    /// Record what of the data ends the attempt.
    fn fail(&mut self, premise: FailedPremise);
    /// Whether a failure of [`Self::scan`] says that the server knows no such time zone.
    fn lacks_zone(&self, _error: &Self::Error) -> bool {
        false
    }
    /// A failure of [`Self::scan`] that stands for another statement too.
    fn again(&mut self, _error: &Self::Error) {}
}

/// End the attempt with `premise`: the error of `<FAMILY>_SOURCE_<label>`.
pub fn refused<O: PremiseOwner>(owner: &mut O, premise: FailedPremise, label: &str) -> O::Error {
    owner.fail(premise);
    let label = format!("{}_SOURCE_{label}", O::FAMILY.to_uppercase());
    Raised::from(ExecutionError::new(&label)).into()
}

/// Verify the premises of `request` as `verify` says: the first that does not hold ends the attempt.
/// The time zones that the statement names come first, then the collations of a relation, as only the
/// catalog tells them. An attempt of `check()` verifies none here: `run_checks` does, for each rule,
/// whose own statement fails by name in a time zone without rules.
///
/// # Errors
/// `EXECUTION_TIME_ZONE` for a time zone without rules, `<FAMILY>_SOURCE_COLLATION_MISMATCH` for a
/// column whose collation is not the declared one,
/// `<FAMILY>_SOURCE_NULL_UNPROVEN` or `<FAMILY>_SOURCE_KEY_UNPROVEN` for a premise that the
/// catalog does not prove, `<FAMILY>_SOURCE_NULL_FOUND` or `<FAMILY>_SOURCE_UNIQUE` for one that
/// the data breaks; `POSTGRES_SOURCE_VIEW_READ_TWICE` for a view whose rows a scan need not find
/// again; [`relied_premises`]' and the owner's.
pub fn verify_premises<O: PremiseOwner>(
    owner: &mut O,
    request: &ExecutionRequest,
    verify: Verify,
) -> Result<(), O::Error> {
    if verify == Verify::Trust || rule_reads(request)?.is_some() {
        return Ok(());
    }
    verify_zones(owner, &request.artifact)?;
    let relied = relied_premises(&request.artifact)?;
    verify_relations(owner, &relied, verify, &mut Ledger::default())
}

/// Converts one time in each zone that the statement of `artifact` names, as the statement will.
/// The servers' own lists are no answer: an ordinary MySQL account cannot read one, and
/// PostgreSQL's opens the file of every zone.
fn verify_zones<O: PremiseOwner>(owner: &mut O, artifact: &Artifact) -> Result<(), O::Error> {
    let ArtifactFields::Compiled(artifact) = artifact.fields() else {
        return Err(Raised::from(ExecutionError::new("EXECUTION_ARTIFACT")).into());
    };
    const TIME: &str = "TIMESTAMP '2000-01-01 00:00:00'";
    let records = &artifact.request.verification.completed.root.records;
    for record in records.of("time_zone") {
        // The compiled verifier admits listed names alone, which hold no quote.
        let Value::Str(zone) = record.get("name").map_err(schema_raised)? else {
            return Err(Raised::from(ExecutionError::new("EXECUTION_ARTIFACT")).into());
        };
        let converted = if O::FAMILY == "mysql" {
            format!("CONVERT_TZ({TIME}, '+00:00', '{zone}')")
        } else {
            let zone = postgres_zone(zone);
            format!("({TIME} AT TIME ZONE 'UTC' AT TIME ZONE '{zone}')")
        };
        let known = match owner.scan(&|_| Ok(format!("SELECT {converted} IS NOT NULL"))) {
            Ok(rows) => matches!(&rows[..], [row] if matches!(&row[..],
                [Native::Bool(true)] | [Native::Int(_)] if row[0] != Native::Int(0.into()))),
            Err(error) if owner.lacks_zone(&error) => false,
            Err(error) => return Err(error),
        };
        if !known {
            // No relation is at fault: the public failure names the zone alone.
            let subject = PremiseSubject::Field(zone.clone());
            owner.fail(FailedPremise::new("", "", subject));
            return Err(Raised::from(ExecutionError::new("EXECUTION_TIME_ZONE")).into());
        }
    }
    Ok(())
}

/// Why a fact does not hold.
enum Failed<E> {
    /// The premise that is not so, and the label of why.
    Premise(FailedPremise, &'static str),
    /// The scan that would have told failed.
    Scan(E),
}

/// What an attempt found of each fact that it looked at, a [`RelationPremises`] of one: `None`
/// where it holds. The rules of `check()` share it, so no fact is measured twice.
pub struct Ledger<E>(Vec<(RelationPremises, Option<Failed<E>>)>);

impl<E> Default for Ledger<E> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<E> Ledger<E> {
    /// What is known of `fact`: `None` where nothing is.
    fn found(&self, fact: &RelationPremises) -> Option<Option<&Failed<E>>> {
        let (_, found) = self.0.iter().find(|(known, _)| known == fact)?;
        Some(found.as_ref())
    }

    /// Records that `fact` does not hold.
    fn fail(&mut self, fact: RelationPremises, count: Option<i64>, label: &'static str) {
        let subject = match (
            &fact.keys[..],
            fact.non_null.first(),
            fact.collations.first(),
        ) {
            ([key], ..) => key_subject(key),
            (_, Some(column), _) | (_, _, Some((column, _))) => {
                PremiseSubject::Field(column.clone())
            }
            _ => PremiseSubject::Relation,
        };
        let premise = FailedPremise {
            count,
            ..FailedPremise::new(&fact.namespace, &fact.name, subject)
        };
        self.0.push((fact, Some(Failed::Premise(premise, label))));
    }
}

/// `premises` as facts of one each: the collations, which only the catalog tells, then the columns
/// that hold no NULL, then the keys.
fn single(premises: &RelationPremises) -> Vec<RelationPremises> {
    let none = RelationPremises {
        non_null: Vec::new(),
        keys: Vec::new(),
        collations: Vec::new(),
        ..premises.clone()
    };
    let collations = premises.collations.iter().map(|declared| RelationPremises {
        collations: vec![declared.clone()],
        ..none.clone()
    });
    let non_null = premises.non_null.iter().map(|column| RelationPremises {
        non_null: vec![column.clone()],
        ..none.clone()
    });
    let keys = premises.keys.iter().map(|key| RelationPremises {
        keys: vec![key.clone()],
        ..none.clone()
    });
    collations.chain(non_null).chain(keys).collect()
}

/// [`verify_premises`] of the premises `relied`; `ledger` holds what the attempt knows already.
///
/// # Errors
/// As [`verify_premises`]', and again for a fact that the ledger knows not to hold.
pub fn verify_relations<O: PremiseOwner>(
    owner: &mut O,
    relied: &[RelationPremises],
    verify: Verify,
    ledger: &mut Ledger<O::Error>,
) -> Result<(), O::Error> {
    if verify == Verify::Trust {
        return Ok(());
    }
    for premises in relied {
        let facts = single(premises);
        holds(owner, &facts, ledger)?;
        let known = |fact: &RelationPremises| ledger.found(fact).is_some();
        let mut rest = premises.clone();
        for fact in facts.iter().filter(|fact| known(fact)) {
            rest.non_null
                .retain(|column| !fact.non_null.contains(column));
            rest.keys.retain(|key| !fact.keys.contains(key));
            (rest.collations).retain(|declared| !fact.collations.contains(declared));
        }
        if single(&rest).is_empty() {
            continue;
        }
        let catalog = owner.facts(&rest).inspect_err(|_| {
            let subject = PremiseSubject::Relation;
            owner.fail(FailedPremise::new(&rest.namespace, &rest.name, subject));
        })?;
        let unproven = rest.unproven(O::FAMILY, &catalog);
        let left = single(&unproven);
        let proven = single(&rest)
            .into_iter()
            .filter(|fact| !left.contains(fact));
        ledger.0.extend(proven.map(|fact| (fact, None)));
        for fact in left {
            if !fact.collations.is_empty() {
                ledger.fail(fact, None, "COLLATION_MISMATCH");
            } else if verify != Verify::Data {
                let null = fact.keys.is_empty();
                let label = if null {
                    "NULL_UNPROVEN"
                } else {
                    "KEY_UNPROVEN"
                };
                ledger.fail(fact, None, label);
            }
        }
        // A collation that differs ends the statement before a scan.
        holds(owner, &facts, ledger)?;
        if verify == Verify::Data && !single(&unproven).is_empty() {
            owner.scans_once(&unproven)?;
            measure(owner, &unproven, ledger)?;
            holds(owner, &facts, ledger)?;
        }
    }
    Ok(())
}

/// The failure of the first of `facts` that `ledger` knows not to hold.
fn holds<O: PremiseOwner>(
    owner: &mut O,
    facts: &[RelationPremises],
    ledger: &Ledger<O::Error>,
) -> Result<(), O::Error> {
    match facts.iter().find_map(|fact| ledger.found(fact).flatten()) {
        None => Ok(()),
        Some(Failed::Premise(premise, label)) => Err(refused(owner, premise.clone(), label)),
        Some(Failed::Scan(error)) => {
            owner.again(error);
            Err(error.clone())
        }
    }
}

/// Records in `ledger` which of the columns and keys of `rest` the data breaks, up to the first.
fn measure<O: PremiseOwner>(
    owner: &mut O,
    rest: &RelationPremises,
    ledger: &mut Ledger<O::Error>,
) -> Result<(), O::Error> {
    let columns = RelationPremises {
        keys: Vec::new(),
        ..rest.clone()
    };
    let mut broken = false;
    if !rest.non_null.is_empty() {
        let rows = match owner.scan(&|remaining| null_counts(O::FAMILY, rest, remaining)) {
            Ok(rows) => rows,
            Err(error) => {
                let failed = |fact| (fact, Some(Failed::Scan(error.clone())));
                ledger.0.extend(single(&columns).into_iter().map(failed));
                return Err(error);
            }
        };
        let counts = rows.first().map(Vec::as_slice).unwrap_or_default();
        if counts.len() != rest.non_null.len() {
            return Err(Raised::from(ExecutionError::new("EXECUTION_METADATA")).into());
        }
        for (fact, count) in single(&columns).into_iter().zip(counts) {
            match whole(count) {
                Some(0) => ledger.0.push((fact, None)),
                count => {
                    broken = true;
                    ledger.fail(fact, count, "NULL_FOUND");
                }
            }
        }
    }
    for key in &rest.keys {
        if broken {
            break;
        }
        let fact = RelationPremises {
            non_null: Vec::new(),
            keys: vec![key.clone()],
            ..rest.clone()
        };
        match owner.scan(&|remaining| key_scan(O::FAMILY, rest, key, remaining)) {
            Ok(found) if found.is_empty() => ledger.0.push((fact, None)),
            Ok(_) => {
                // The duplicate stands when its count fails; the attempt's deadline and a cancel
                // still name themselves.
                let count = (owner
                    .scan(&|remaining| key_count(O::FAMILY, rest, key, remaining))
                    .ok())
                .and_then(|rows| whole(rows.first()?.first()?));
                broken = true;
                ledger.fail(fact, count, "UNIQUE");
            }
            Err(error) => {
                ledger.0.push((fact, Some(Failed::Scan(error.clone()))));
                return Err(error);
            }
        }
    }
    Ok(())
}

fn whole(value: &Native) -> Option<i64> {
    match value {
        Native::Int(n) => int(n),
        _ => None,
    }
}

/// The first words of a data statement. The server ends a MySQL one after `remaining` seconds, at
/// most 10 s (`MAX_EXECUTION_TIME`, never 0, which would set no limit), so it never runs on after
/// its client has stopped reading (P87 S0 P4b).
fn select(family: &str, remaining: f64) -> String {
    if family == "mysql" {
        format!("SELECT /*+ {} {MYSQL_PINS} */", mysql_bound(remaining))
    } else {
        "SELECT".to_owned()
    }
}

/// The hint that ends a MySQL statement ([`select`]).
pub(crate) fn mysql_bound(remaining: f64) -> String {
    let ms = (remaining * 1000.0).ceil().clamp(1.0, 10_000.0) as u64;
    format!("MAX_EXECUTION_TIME({ms})")
}

fn quoted(family: &str, value: &str) -> Result<String, Raised> {
    identifier(value, family).map_err(|error| Raised::new("SourceAdmissionError", &error.0))
}

fn relation(family: &str, premises: &RelationPremises) -> Result<String, Raised> {
    Ok(quoted(family, &premises.namespace)? + "." + &quoted(family, &premises.name)?)
}

/// How many rows hold NULL in each of the premises' columns, in their order: one row.
///
/// # Errors
/// `SourceAdmissionError` `SOURCE_IDENTIFIER` for an identifier the route cannot quote.
pub fn null_counts(
    family: &str,
    premises: &RelationPremises,
    remaining: f64,
) -> Result<String, Raised> {
    let counts = (premises.non_null.iter())
        .map(|column| {
            let column = quoted(family, column)?;
            Ok(if family == "mysql" {
                format!("COUNT(CASE WHEN {column} IS NULL THEN 1 END)")
            } else {
                format!("count(*) FILTER (WHERE {column} IS NULL)")
            })
        })
        .collect::<Result<Vec<_>, Raised>>()?;
    Ok(format!(
        "{} {} FROM {}",
        select(family, remaining),
        counts.join(", "),
        relation(family, premises)?
    ))
}

/// The scan of one key under Pietto's `==`: rows with a NULL in the key take no part
/// (NULLS_DISTINCT, the only policy the compiled verifier admits), each key as its [`key_term`],
/// and any row back is a duplicate. MySQL's `SQL_BIG_RESULT` sorts instead of filling a temporary
/// table (P87 S0 P2: 2.65 s against 175-232 s for 4M `Text` rows; the `CASE` of a `Float` holds
/// either way). MySQL also warns where a key column has the name of an output, which for a bare `1`
/// is `1`, so the output has an empty name, as no column can.
///
/// # Errors
/// As [`null_counts`]'.
pub fn key_scan(
    family: &str,
    premises: &RelationPremises,
    key: &[KeyField],
    remaining: f64,
) -> Result<String, Raised> {
    let words = if family == "mysql" {
        " SQL_BIG_RESULT 1 AS ``"
    } else {
        " 1"
    };
    let groups = repeated(family, premises, key)?;
    Ok(format!(
        "{}{words} {groups} LIMIT 1",
        select(family, remaining)
    ))
}

/// How many values of a key more than one row holds: one row.
///
/// # Errors
/// As [`null_counts`]'.
pub fn key_count(
    family: &str,
    premises: &RelationPremises,
    key: &[KeyField],
    remaining: f64,
) -> Result<String, Raised> {
    let groups = repeated(family, premises, key)?;
    let head = select(family, remaining);
    Ok(if family == "mysql" {
        format!("{head} COUNT(*) FROM (SELECT SQL_BIG_RESULT 1 AS `` {groups}) AS `d`")
    } else {
        format!("{head} count(*) FROM (SELECT 1 {groups}) AS \"d\"")
    })
}

/// The groups of more than one row that hold one value of `key`, none of it NULL.
fn repeated(family: &str, premises: &RelationPremises, key: &[KeyField]) -> Result<String, Raised> {
    let (mut tests, mut groups) = (Vec::new(), Vec::new());
    for field in key {
        let column = quoted(family, &field.column)?;
        tests.push(format!("({column} IS NOT NULL)"));
        groups.push(key_term(family, &field.type_name, column));
    }
    Ok(format!(
        "FROM {} WHERE {} GROUP BY {} HAVING (count(*) > 1)",
        relation(family, premises)?,
        tests.join(" AND "),
        groups.join(", ")
    ))
}

/// MySQL proves non-null columns of a base table or a plain projection of one, and unique
/// indexes of whole columns of a base table.
///
/// # Errors
/// The catalog reads'.
pub fn mysql_facts(
    owner: &MySQLExecution,
    premises: &RelationPremises,
) -> Result<RelationFacts, MySQLError> {
    let names = [text(&premises.namespace), text(&premises.name)];
    let mut facts = RelationFacts::default();
    let view = owner
        ._views
        .get(&(premises.namespace.clone(), premises.name.clone()));
    // Every view still has a catalog collation, including one that cannot prove NOT NULL.
    if !premises.non_null.is_empty() {
        let (_, columns) = data_read(owner, NULLABLE_SQL, &names)?;
        facts.not_null = (columns.iter())
            .filter(|row| row.get(1).and_then(string).as_deref() == Some("NO"))
            .filter_map(|row| row.first().and_then(string))
            .filter(|name| view.is_none_or(|v| v.plain.contains(name)))
            .collect();
    }
    if view.is_none() && !premises.keys.is_empty() {
        let (_, parts) = data_read(owner, UNIQUE_SQL, &names)?;
        let mut indexes: IndexMap<String, Option<Vec<String>>> = IndexMap::new();
        for part in &parts {
            let index = (part.first().and_then(string))
                .ok_or_else(|| ExecutionError::new("MYSQL_SOURCE_METADATA_REQUIRED"))?;
            // An expression has no column, and a prefix has a length.
            let column = (part.get(2) == Some(&Native::None))
                .then(|| part.get(1).and_then(string))
                .flatten();
            let columns = indexes.entry(index).or_insert_with(|| Some(Vec::new()));
            match (column, &mut *columns) {
                (Some(column), Some(known)) => known.push(column),
                _ => *columns = None,
            }
        }
        facts.unique = indexes.into_values().flatten().collect();
    }
    if !premises.collations.is_empty() {
        let (_, columns) = data_read(owner, MYSQL_COLLATIONS_SQL, &names)?;
        facts.collations = (columns.iter())
            .filter_map(|row| Some((row.first().and_then(string)?, row.get(1).and_then(string)?)))
            .collect();
    }
    Ok(facts)
}

/// The columns of one relation, and whether each may be NULL.
pub const NULLABLE_SQL: &str = "SELECT COLUMN_NAME,IS_NULLABLE FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=%s AND TABLE_NAME=%s ORDER BY ORDINAL_POSITION";

/// The parts of one base table's unique indexes, each index together; a view has none.
pub const UNIQUE_SQL: &str = "SELECT INDEX_NAME,COLUMN_NAME,SUB_PART FROM information_schema.STATISTICS WHERE TABLE_SCHEMA=%s AND TABLE_NAME=%s AND NON_UNIQUE=0 ORDER BY INDEX_NAME,SEQ_IN_INDEX";

/// What PostgreSQL's catalog says of the relation of `premises`, read in the attempt's snapshot
/// over the relations that qualified it.
///
/// # Errors
/// `POSTGRES_SOURCE_CATALOG_REQUIRED` for a relation that did not qualify; the catalog reads'.
pub fn postgres_facts<O: QualifiedOwner>(
    owner: &mut O,
    premises: &RelationPremises,
) -> Result<RelationFacts, OwnerError> {
    let Some(qualification) = owner.owner_qualification().cloned() else {
        return Err(required().into());
    };
    let mut catalog = Catalog {
        owner,
        replies: &qualification.replies,
        validated: Vec::new(),
        actions: BTreeMap::new(),
    };
    let arguments = [
        PyValue::Str(premises.namespace.as_str().into()),
        PyValue::Str(premises.name.as_str().into()),
    ];
    let root = (catalog.replies.iter())
        .filter(|reply| reply.kind == "resolve")
        .find(|reply| {
            (reply.arguments.iter().zip(&arguments))
                .all(|(a, b)| matches!((a, b), (PyValue::Str(a), PyValue::Str(b)) if a == b))
        })
        .and_then(|reply| reply.rows.first()?.first())
        .and_then(number)
        .ok_or_else(required)?;
    let mut facts = RelationFacts::default();
    for column in &premises.non_null {
        if catalog.not_null(root, column, true)? {
            facts.not_null.insert(column.clone());
        }
    }
    // A unique index of a table covers no row of its inheritance children; a valid one of a
    // partitioned table covers every partition, and a view has none. A materialized view
    // proves no key either: the contract's author promises its keys, as a view's.
    let kind = catalog.kind(root)?;
    let inherited = kind == "r" && !catalog.rows("children", root)?.is_empty();
    if !premises.keys.is_empty() && !["v", "m"].contains(&kind) && !inherited {
        let mut indexes: IndexMap<i64, Vec<String>> = IndexMap::new();
        for part in catalog_reply(catalog.owner, "unique_indexes", root)? {
            let [index, PyValue::Str(column)] = &part[..] else {
                return Err(required().into());
            };
            let index = number(index).ok_or_else(required)?;
            let column = column.as_str().ok_or_else(required)?;
            indexes.entry(index).or_default().push(column.to_owned());
        }
        facts.unique = indexes.into_values().collect();
    }
    if !premises.collations.is_empty() {
        for row in catalog_reply(catalog.owner, "collations", root)? {
            let [PyValue::Str(column), PyValue::Str(name)] = &row[..] else {
                return Err(required().into());
            };
            let (column, name) = (column.as_str(), name.as_str());
            let (column, name) = (column.zip(name)).ok_or_else(required)?;
            facts
                .collations
                .insert((column.to_owned(), name.to_owned()));
        }
    }
    Ok(facts)
}

fn required() -> ExecutionError {
    ExecutionError::new("POSTGRES_SOURCE_CATALOG_REQUIRED")
}

fn number(value: &PyValue) -> Option<i64> {
    match value {
        PyValue::Int(n) => int(n),
        _ => None,
    }
}

/// The qualified relations' catalog rows, and what was read from them.
struct Catalog<'a, O: QualifiedOwner> {
    owner: &'a mut O,
    replies: &'a [CatalogReply],
    /// Each table read, with its columns that a validated NOT NULL constraint names.
    validated: Vec<(i64, BTreeSet<String>)>,
    actions: Actions,
}

/// Each view read, with its rewrite tree: parsing one takes milliseconds when the view is wide, and
/// each column of the view asks for it.
type Actions = BTreeMap<i64, Tree>;

impl<'a, O: QualifiedOwner> Catalog<'a, O> {
    /// The rows of the qualifying read `kind` of the relation `oid`.
    fn rows(&self, kind: &str, oid: i64) -> Result<&'a [Vec<PyValue>], ExecutionError> {
        (self.replies.iter())
            .find(|reply| {
                reply.kind == kind && reply.arguments.first().and_then(number) == Some(oid)
            })
            .map(|reply| &reply.rows[..])
            .ok_or_else(required)
    }

    /// `pg_class.relkind`.
    fn kind(&self, oid: i64) -> Result<&'a str, ExecutionError> {
        match self
            .rows("relation", oid)?
            .first()
            .and_then(|row| row.get(3))
        {
            Some(PyValue::Str(kind)) => kind.as_str().ok_or_else(required),
            _ => Err(required()),
        }
    }

    /// The position of a column, or the name at a position.
    fn attribute(
        &self,
        oid: i64,
        wanted: impl Fn(i64, &str) -> bool,
    ) -> Result<Option<(i64, &'a str)>, ExecutionError> {
        Ok((self.rows("attributes", oid)?.iter()).find_map(|row| {
            let [position, PyValue::Str(name), ..] = &row[..] else {
                return None;
            };
            let (position, name) = (number(position)?, name.as_str()?);
            wanted(position, name).then_some((position, name))
        }))
    }

    /// Whether no row that a read of `column` returns holds NULL: a validated constraint of the
    /// table itself and, when the read takes them, of each inheritance child or partition; for a
    /// view, a plain reference to such a column.
    fn not_null(&mut self, oid: i64, column: &str, inherit: bool) -> Result<bool, OwnerError> {
        if self.kind(oid)? == "v" {
            let Some((position, _)) = self.attribute(oid, |_, name| name == column)? else {
                return Ok(false);
            };
            let Some((base, position, inherit)) = self.referenced(oid, position)? else {
                return Ok(false);
            };
            let Some((_, column)) = self.attribute(base, |at, _| at == position)? else {
                return Ok(false);
            };
            return self.not_null(base, column, inherit);
        }
        if !self.validated.iter().any(|(table, _)| *table == oid) {
            let mut columns = BTreeSet::new();
            for row in catalog_reply(self.owner, "not_null", oid)? {
                let [PyValue::Str(name)] = &row[..] else {
                    return Err(required().into());
                };
                columns.insert(name.as_str().ok_or_else(required)?.to_owned());
            }
            self.validated.push((oid, columns));
        }
        if !(self.validated.iter())
            .any(|(table, columns)| *table == oid && columns.contains(column))
        {
            return Ok(false);
        }
        if inherit {
            for child in self.rows("children", oid)? {
                let child = child.first().and_then(number).ok_or_else(required)?;
                if !self.not_null(child, column, true)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// [`reference`] over the rewrite action of `view`.
    fn referenced(
        &mut self,
        view: i64,
        position: i64,
    ) -> Result<Option<(i64, i64, bool)>, OwnerError> {
        let Some(PyValue::Str(action)) =
            (self.rows("rewrite", view)?.first()).and_then(|row| row.get(5))
        else {
            return Err(required().into());
        };
        let action = action.as_str().ok_or_else(required)?;
        Ok(reference(&mut self.actions, view, action, position)?)
    }
}

/// The relation, column position and inheritance of the reference that the output at `position` of
/// `view`, whose rewrite action is `action`, is; `None` for an expression, a column of a subquery, a
/// set operation's output and one on the side of an outer JOIN that may be missing. `read` keeps the
/// tree, so a view is parsed once.
fn reference(
    read: &mut Actions,
    view: i64,
    action: &str,
    position: i64,
) -> Result<Option<(i64, i64, bool)>, ExecutionError> {
    let tree = match read.entry(view) {
        Entry::Occupied(known) => known.into_mut(),
        Entry::Vacant(new) => new.insert(parse_native(action)?),
    };
    Ok(plain_reference(tree, position))
}

/// [`reference`] over the view's rewrite tree.
fn plain_reference(action: &Tree, position: i64) -> Option<(i64, i64, bool)> {
    fn node<'t>(value: &'t Tree, tag: &str) -> Option<&'t Node> {
        match value {
            Tree::Node(node) if node.tag == tag => Some(node),
            _ => None,
        }
    }
    fn field<'t>(node: &'t Node, name: &str) -> Option<&'t Tree> {
        node.get(name).ok()
    }
    fn whole(value: &Tree) -> Option<i64> {
        match value {
            Tree::Int(n) => i64::try_from(*n).ok(),
            _ => None,
        }
    }
    let Tree::List(queries) = action else {
        return None;
    };
    let [query] = &queries[..] else {
        return None;
    };
    let query = node(query, "QUERY")?;
    if *field(query, "setOperations")? != Tree::None {
        return None;
    }
    let Tree::List(targets) = field(query, "targetList")? else {
        return None;
    };
    let target = (targets.iter())
        .filter_map(|target| node(target, "TARGETENTRY"))
        .find(|target| field(target, "resno").and_then(whole) == Some(position))?;
    let var = node(field(target, "expr")?, "VAR")?;
    // An empty Bitmapset is `(b)`.
    let Tree::List(nulling) = field(var, "varnullingrels")? else {
        return None;
    };
    if whole(field(var, "varlevelsup")?)? != 0 || nulling.len() != 1 {
        return None;
    }
    let Tree::List(table) = field(query, "rtable")? else {
        return None;
    };
    let entry = whole(field(var, "varno")?)?.checked_sub(1)?;
    let entry = node(table.get(usize::try_from(entry).ok()?)?, "RANGETBLENTRY")?;
    if whole(field(entry, "rtekind")?)? != 0 {
        return None;
    }
    let Tree::Bool(inherit) = field(entry, "inh")? else {
        return None;
    };
    Some((
        whole(field(entry, "relid")?)?,
        whole(field(var, "varattno")?)?,
        *inherit,
    ))
}

#[cfg(test)]
mod tests {
    use super::{Actions, reference};

    /// A view's rewrite tree in PostgreSQL 18's words, cut to the fields that the proof reads.
    const VIEW: &str = "({QUERY :rtable ({RANGETBLENTRY :rtekind 0 :relid 16384 :inh true}) \
        :targetList ({TARGETENTRY :expr {VAR :varno 1 :varattno 7 :varnullingrels (b) \
        :varlevelsup 0} :resno 1} {TARGETENTRY :expr {FUNCEXPR :funcid 754} :resno 2}) \
        :setOperations <>})";

    fn read(tree: &str, position: i64) -> Option<(i64, i64, bool)> {
        reference(&mut Actions::new(), 1, tree, position).expect("a tree")
    }

    #[test]
    fn only_a_plain_reference_to_a_table_that_no_join_may_miss_is_one() {
        assert_eq!(read(VIEW, 1), Some((16384, 7, true)));
        // An expression, and no such column.
        assert_eq!(read(VIEW, 2), None);
        assert_eq!(read(VIEW, 3), None);
        for (from, to) in [
            // The outer side of a JOIN.
            (":varnullingrels (b)", ":varnullingrels (b 3)"),
            // An outer query's column, and a subquery's.
            (":varlevelsup 0", ":varlevelsup 1"),
            (":rtekind 0", ":rtekind 1"),
            // A set operation, whose outputs name its first arm.
            (
                ":setOperations <>",
                ":setOperations {SETOPERATIONSTMT :op 0}",
            ),
        ] {
            assert!(VIEW.contains(from), "{from}");
            assert_eq!(read(&VIEW.replace(from, to), 1), None, "{to}");
        }
    }
    /// Another column of a view reads the kept tree: here its text no longer parses.
    #[test]
    fn a_view_s_rewrite_tree_is_parsed_once() {
        let mut actions = Actions::new();
        let mut at = |view, action, position| reference(&mut actions, view, action, position);
        let plain = Some((16384, 7, true));
        assert_eq!(at(1, VIEW, 1), Ok(plain));
        assert_eq!(at(1, "(", 1), Ok(plain));
        assert_eq!(at(1, "(", 2), Ok(None));
        assert!(at(2, "(", 1).is_err());
    }
}
