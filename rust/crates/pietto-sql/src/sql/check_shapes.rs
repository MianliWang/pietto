//! The SQL of data rules (Q16a): for each rule a statement that counts its violations in one row
//! and column, `violations`, and one that selects the violating rows.
//!
//! A `not_null`, `unique`, `enum` or `references` rule is a fixed shape over its source, written
//! here for each target and independent of what the target's query emitter admits. Its Text and
//! enum comparisons are by code point, whatever the column's collation, and MySQL compares a Float
//! key by its value, so `-0.0` is `0.0`. Any other rule is the query of its violating rows
//! (`data_rules::violation_queries`), which the target's query emitter writes, with its limits.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::HashMap;
use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::{
    DefinitionIR, ExpressionIR, FieldRefIR, FileRelationsIR, RelationIR, RelationSourceIR,
    RowFieldIR, ScriptIR, SourceIR, StaticValue, SymbolId, TypeKindIR,
};
use pietto_semantic::semantic::model::DeclaredDigits;

use crate::sql::branch_guards::for_reader;
use crate::sql::early_tests::{Certain, for_statement, simple};
use crate::sql::filter_guards::reads_relation;
use crate::sql::latest_rows::limit_first;
use crate::sql::model::{SqlArtifact, SqlArtifactKind, SqlResult};
use crate::sql::mysql_ctes::{declared, equalities_of_any, map_fields};
use crate::sql::mysql_durations::read_as_held;
use crate::sql::mysql_expressions::{
    Facts, enum_labels, fails_itself, file_facts, walk_steps, with_facts,
};
use crate::sql::mysql_nulls::Nulls;
use crate::sql::mysql_pairs::{Operand, PairTest, again, bounded, pair_test};
use crate::sql::mysql_relations::{
    _caseless_duplicate_outputs, _mysql_table_name, MySqlEmission, adds_window_doubles,
    hold_values, refuse_clamped_sums, refuse_inexact_decimals, refuse_wide_quantiles,
    render_mysql_statement,
};
use crate::sql::mysql_render::DATE_IS_NULL;
use crate::sql::mysql_texts::TextReader;
use crate::sql::postgres::{guarded, server_limit_reason};
use crate::sql::relations::{
    _postgres_table_name, _relation_dependencies, Relations, Sources, casefold, needs_a_select,
    refuse_time_types, refused_time, relation_expressions, render_file_relation, time_relations,
};
use crate::sql::render::{SqlErrorKind, SqlResultOf, value_error};
use crate::sql::sets::mysql_operands;
use crate::sql::sqlite_relations::{File, holds, render_check_rows, table_name};
use crate::sql::{mysql_render, render, sqlite, sqlite_render};

/// The count statement's one column.
const VIOLATIONS: &str = "violations";
/// The names of the relations of a query, which hold no rule's name: a target may not take one so
/// long. `BODY` is the relation that the query of the violations reads, where it reads one.
const ROWS: &str = "check rows";
const BODY: &str = "check body";

/// One rule to emit.
#[derive(Debug, Clone)]
pub struct CheckRule {
    /// The rule's kind and name, which its artifacts and refusal name.
    pub kind: &'static str,
    pub name: String,
    pub location: Arc<SourceLocation>,
    pub body: CheckBody,
}

/// What violates a rule.
#[derive(Debug, Clone)]
pub enum CheckBody {
    /// A row of `source` whose `field` is NULL.
    NotNull {
        source: Arc<SourceIR>,
        field: String,
    },
    /// A value of the key `fields`, none of them NULL, that more than one row of `source` has.
    Unique {
        source: Arc<SourceIR>,
        fields: Vec<String>,
    },
    /// A row of `source` whose `field` is neither NULL nor one of `labels`.
    Enum {
        source: Arc<SourceIR>,
        field: String,
        labels: Vec<String>,
    },
    /// A row of `source` with no `guarded` field NULL that matches no row of `parent`, where each
    /// pair of `fields` is a field of `source` and the equal field of `parent`. `keyed`: the shape
    /// of `parent` declares a key among these fields of it.
    References {
        source: Arc<SourceIR>,
        parent: Arc<SourceIR>,
        fields: Vec<(String, String)>,
        guarded: Vec<String>,
        keyed: bool,
    },
    /// A row of the relation `rows`, which reads only `body` where that is given.
    Query {
        rows: Arc<RelationIR>,
        body: Option<Arc<RelationIR>>,
    },
}

/// The target of an emission, with what its query emitter reads besides the IR.
#[derive(Debug, Clone, Copy)]
pub enum CheckTarget<'a> {
    Postgres(&'a FileRelationsIR),
    MySql(&'a DeclaredDigits, &'a FileRelationsIR),
    /// The name of a top-level constant that the file declares, which SQLite queries refuse.
    Sqlite(Option<&'a str>, &'a FileRelationsIR),
}

/// Add to `result` two artifacts for each rule, its count and its rows, both named as the rule, or
/// the refusal of each rule that the target cannot state. Where the SQL of `result` passes `limit`
/// bytes it keeps no artifact and the answer is false: no other rule is to be emitted.
pub fn emit_checks(
    script_ir: &ScriptIR,
    target: CheckTarget<'_>,
    rules: &[CheckRule],
    limit: usize,
    result: &mut SqlResult,
) -> bool {
    let mut sources = Sources::new();
    let mut relations = Relations::new();
    for definition in &script_ir.definitions {
        match definition {
            DefinitionIR::SourceIR(source) => {
                sources.insert(source.symbol.clone(), source.clone());
            }
            DefinitionIR::RelationIR(relation) => {
                relations.insert(relation.symbol.clone(), relation.clone());
            }
            _ => {}
        }
    }
    let unwritten: &[&str] = match target {
        CheckTarget::Sqlite(..) => &["Instant"],
        _ => &[],
    };
    let mut timed = time_relations(&relations, &sources, unwritten);
    for rule in rules {
        if let CheckBody::Query { rows, body } = &rule.body {
            for relation in body.iter().chain([rows]) {
                timed.remove(&relation.symbol);
                let reason = refused_time(rule_expressions(relation), &sources, unwritten);
                timed.extend(reason.map(|reason| (relation.symbol.clone(), reason)));
            }
        }
    }
    let (mut nulls, mut facts) = (Nulls::default(), Facts::default());
    if let CheckTarget::MySql(digits, blocks) = target {
        hold_values(&mut sources, &relations, blocks);
        mysql_operands(&mut sources, &mut relations, &declared(script_ir, &[]));
        read_as_held(&mut relations);
        nulls = Nulls::read_in(&mut relations);
        equalities_of_any(&mut relations);
        facts = file_facts(&relations, Some(digits));
        facts.enums = enum_labels(script_ir);
        facts.steps = walk_steps(&relations, blocks);
    }
    let mut emission = Emission {
        target,
        sources,
        relations,
        timed,
        nulls,
        facts,
        mysql: MySqlEmission::new(false),
        window_doubles: false,
    };
    emission.mysql.facts.declared = Arc::new(declared(script_ir, &[]));
    let mut emitted: usize = result.artifacts.iter().map(|item| item.sql.len()).sum();
    for rule in rules {
        let refused_at = |reason: &str, location: &Arc<SourceLocation>| {
            Arc::new(Diagnostic {
                code: "PIE-B1000".to_owned(),
                severity: Severity::Error,
                message: format!(
                    "{} SQL emission refuses {} rule {}. {reason}",
                    target.name(),
                    rule.kind,
                    rule.name
                )
                .into(),
                location: location.clone(),
                suggestion: None,
                fixes: Vec::new(),
                related: Vec::new(),
            })
        };
        let refused = |reason: &str| refused_at(reason, &rule.location);
        if let CheckBody::Query { rows, body } = &rule.body {
            let apart = body.iter().chain([rows]).find_map(|relation| {
                needs_a_select(relation, &emission.relations, target.blocks())
            });
            if let Some((reason, location)) = apart {
                result.diagnostics.push(refused_at(&reason, &location));
                continue;
            }
        }
        emission.window_doubles = false;
        let statements = emission.statements(&rule.body).and_then(|(count, rows)| {
            let needs = mysql_render::MysqlNeeds {
                windows: emission.window_doubles,
                ..Default::default()
            };
            let pinned = |sql| target.pinned(sql, needs);
            Ok((pinned(count)?, pinned(rows)?))
        });
        let statements = match statements {
            Ok((count, rows)) => {
                emitted = emitted
                    .saturating_add(count.len())
                    .saturating_add(rows.len());
                (emitted <= limit).then_some((count, rows))
            }
            Err(error) if error.kind == SqlErrorKind::OutputLimit => None,
            Err(error) => {
                result.diagnostics.push(refused(&error.message));
                continue;
            }
        };
        let Some((count, rows)) = statements else {
            result.artifacts.clear();
            result.diagnostics.push(refused(
                "Emitted SQL exceeds the 64 MiB output limit; select one rule with --name",
            ));
            return false;
        };
        for (kind, sql) in [
            (SqlArtifactKind::Check, count),
            (SqlArtifactKind::CheckRows, rows),
        ] {
            result.artifacts.push(Arc::new(SqlArtifact {
                name: rule.name.clone(),
                kind,
                sql,
            }));
        }
    }
    true
}

/// What the relation of a rule computes or tests: all but the columns that it only shows as its
/// source stores them. No rule has a DISTINCT, which would compare them.
fn rule_expressions(relation: &RelationIR) -> Vec<ExpressionIR> {
    let mut relation = relation.clone();
    (relation.projections).retain(|item| !matches!(item.expression, ExpressionIR::FieldRefIR(_)));
    relation_expressions(&relation)
}

struct Emission<'a> {
    target: CheckTarget<'a>,
    sources: Sources,
    relations: Relations,
    /// The relations that the target does not write yet (`refuse_time_types`).
    timed: HashMap<Arc<SymbolId>, String>,
    /// What the MySQL SQL of the file reads as None, and what else it knows of its outputs.
    nulls: Nulls,
    facts: Facts,
    mysql: MySqlEmission,
    /// Whether the MySQL SQL of the rule has a window that adds up DOUBLE values.
    window_doubles: bool,
}

impl Emission<'_> {
    /// The count and the rows of what violates a rule.
    fn statements(&mut self, body: &CheckBody) -> SqlResultOf<(String, String)> {
        let target = self.target;
        match body {
            CheckBody::NotNull { source, field } => {
                let known = (source.row_schema.fields.iter()).find(|item| item.name == *field);
                let day = known.is_some_and(|item| {
                    let kind = &item.type_ref;
                    kind.canonical_kind == TypeKindIR::Builtin
                        && matches!(
                            kind.canonical_name.as_str(),
                            "Date" | "Timestamp" | "Instant"
                        )
                });
                let test = match target {
                    CheckTarget::MySql(..) if day => DATE_IS_NULL,
                    _ => "IS NULL",
                };
                let absent = format!("{} {test}", target.column("s", field)?);
                target.rows_where(source, &[absent])
            }
            CheckBody::Enum {
                source,
                field,
                labels,
            } => {
                let mut tests = vec![format!("{} IS NOT NULL", target.column("s", field)?)];
                if !labels.is_empty() {
                    let labels = labels
                        .iter()
                        .map(|label| target.text(label))
                        .collect::<SqlResultOf<Vec<_>>>()?;
                    let value = target.key("s", source, field)?;
                    tests.push(format!("{value} NOT IN ({})", labels.join(", ")));
                }
                target.rows_where(source, &tests)
            }
            CheckBody::References {
                source,
                parent,
                fields,
                guarded,
                keyed,
            } => {
                let mut tests = guarded
                    .iter()
                    .map(|field| Ok(format!("{} IS NOT NULL", target.column("s", field)?)))
                    .collect::<SqlResultOf<Vec<_>>>()?;
                let table = format!("{} AS {}", target.table(parent)?, target.quote("q")?);
                let CheckTarget::Sqlite(..) = target else {
                    let equal = (fields.iter())
                        .map(|(child, of)| target.equal((parent, of), (source, child)))
                        .collect::<SqlResultOf<Vec<_>>>()?;
                    tests.push(format!(
                        "NOT EXISTS (SELECT 1 FROM {table} WHERE {})",
                        equal.join(" AND ")
                    ));
                    return target.rows_where(source, &tests);
                };
                // SQLite makes no index for a NOT EXISTS, and without one it reads the parent once
                // for each row. The fixed statement of a project says which text is for which parent,
                // and why (`project_check_emission`).
                let columns = (fields.iter())
                    .map(|(_, of)| target.column("q", of))
                    .collect::<SqlResultOf<Vec<_>>>()?;
                let equal = (fields.iter())
                    .map(|(child, of)| {
                        let of = target.key("q", parent, of)?;
                        Ok((of, target.key("s", source, child)?))
                    })
                    .collect::<SqlResultOf<Vec<_>>>()?;
                if let (true, [first, _, ..]) = (*keyed, columns.as_slice()) {
                    let on = equal.iter().map(|(of, child)| format!("{of} = +{child}"));
                    let on = on.collect::<Vec<_>>().join(" AND ");
                    let join = format!("\nLEFT JOIN {table} ON {on}");
                    tests.push(format!("{first} IS NULL"));
                    return target.joined_rows(source, &join, &tests);
                }
                let values: Vec<_> = equal.into_iter().map(|(_, child)| child).collect();
                tests.push(format!(
                    "CASE WHEN ({}) IN (SELECT {} FROM {table}) THEN 0 ELSE 1 END",
                    values.join(", "),
                    columns.join(", ")
                ));
                target.rows_where(source, &tests)
            }
            CheckBody::Unique { source, fields } => {
                let rows = target.repeated_keys(source, fields)?;
                Ok((target.count_of(&rows)?, rows))
            }
            CheckBody::Query { rows, body } => {
                let sql = self.query(rows, body.as_ref())?;
                // Below a COUNT SQLite can compute every row of a table or a JOIN first, and then fail for
                // one that the rule leaves out. Behind a LIMIT it computes the rows as the other statement
                // does. Over one source it does so without, in an index alone where one holds the fields.
                let limit = match target {
                    CheckTarget::Sqlite(..)
                        if (sql.starts_with("WITH ") || !rows.joins.is_empty())
                            && !Certain::new(&self.relations, holds).every_row(rows) =>
                    {
                        "\nLIMIT -1"
                    }
                    _ => "",
                };
                Ok((target.count_within(&format!("{sql}{limit}"))?, sql))
            }
        }
    }

    /// `rows` and the relations that it reads with the rows of each page before its asof JOIN, as a query of
    /// the file reads them (`limit_first`). None where `rows` reads no asof JOIN.
    fn split(&self, rows: &Arc<RelationIR>, native: bool) -> Option<Relations> {
        let below = _relation_dependencies(rows, &self.relations).ok()?;
        let mut joins = below.iter().chain([rows]).flat_map(|item| &item.joins);
        joins.any(|join| join.latest.is_some()).then(|| {
            let read = below.iter().chain([rows]);
            let mut split = read
                .map(|item| (item.symbol.clone(), item.clone()))
                .collect();
            limit_first(&mut split, &self.sources, native);
            split
        })
    }

    /// The SQL of the rows of `rows`, which reads `body` where that is given, as [`ROWS`] and
    /// [`BODY`], with the guards that a query of the file has, but for some of those with which the server
    /// would compute or read more rows than the rule asks for.
    fn query(
        &mut self,
        rows: &Arc<RelationIR>,
        body: Option<&Arc<RelationIR>>,
    ) -> SqlResultOf<String> {
        refuse_time_types(rows, &self.relations, &self.timed)?;
        let mut rows = rows.clone();
        let reader = Arc::make_mut(&mut rows);
        reader.name = ROWS.to_owned();
        let mut body = body.cloned();
        if let Some(body) = &mut body {
            let named = std::mem::replace(&mut Arc::make_mut(body).name, BODY.to_owned());
            reader.source = Arc::new(RelationSourceIR {
                name: BODY.to_owned(),
                ..(*reader.source).clone()
            });
            // An `any(...)` over groups reads them by that name. SQLite has no SQL of such a rule yet.
            if !matches!(self.target, CheckTarget::Sqlite(..)) {
                *reader = map_fields(reader, &mut |read| {
                    (read.qualifier == [named.as_str()]).then(|| {
                        Arc::new(FieldRefIR {
                            qualifier: vec![BODY.to_owned()],
                            ..(**read).clone()
                        })
                    })
                });
            }
        }
        if let CheckTarget::MySql(..) = self.target {
            for relation in body.iter_mut().chain([&mut rows]) {
                while self.nulls.read(relation) {}
                self.facts.hold(&[relation]);
            }
        }
        if let Some(body) = body {
            self.relations.insert(body.symbol.clone(), body);
        }
        let target = self.target;
        let fits = |rows: &SqlResultOf<String>| {
            (rows.as_ref()).is_ok_and(|rows| target.count_within(rows).is_ok())
        };
        match target {
            CheckTarget::Postgres(blocks) => {
                let write = |rows: &Arc<RelationIR>, relations: &Relations, fenced| {
                    let blocks = &FileRelationsIR {
                        fenced,
                        ..blocks.clone()
                    };
                    render_file_relation(rows, &self.sources, relations, true, blocks, None)
                };
                let split = self.split(&rows, true);
                let certain = Certain::new(split.as_ref().unwrap_or(&self.relations), simple);
                let valued = &self.mysql.facts.declared.valued;
                // Behind an `OFFSET 0` a table computes a quotient for each of its rows, also for one that
                // `ensure price == 0 or share > 1` or a later `where` asks nothing of.
                guarded(&rows, &certain, valued, false, fits, write)
            }
            CheckTarget::MySql(digits, _) => {
                if let Some((one, other)) = _caseless_duplicate_outputs(&rows) {
                    return Err(value_error(format!(
                        "MySQL reads the outputs {one} and {other} of a derived table as one name; rename one of them"
                    )));
                }
                let texts = TextReader::default().statement(&rows, &self.relations);
                if texts != self.facts.texts {
                    self.mysql.ctes.clear();
                    self.mysql.facts.clear();
                    self.facts.texts = texts;
                }
                let mut sql = with_facts(&mut self.facts, || {
                    render_mysql_statement(&rows, &self.sources, &self.relations, &mut self.mysql)
                })?;
                let split = self.split(&rows, false);
                for item in split.iter().flat_map(|split| split.values()) {
                    let known = self.relations.get(&item.symbol);
                    if known.is_none_or(|known| !Arc::ptr_eq(known, item)) {
                        self.facts.hold(&[item]);
                    }
                }
                let all = split.as_ref().unwrap_or(&self.relations);
                let own = all.get(&rows.symbol).unwrap_or(&rows);
                let early = for_statement(own, &Certain::new(all, simple), |_| true);
                let (own, all) = early.as_ref().map_or((own, all), |(own, all)| (own, all));
                // MySQL stores a table that shows an `any(...)`, and then computes its values for each row. It
                // merges each other one into its reader, which computes a value where it asks for it.
                let stored = |item: &RelationIR| {
                    let mut outputs = item.projections.iter();
                    outputs.any(|output| reads_relation(&output.expression))
                };
                let guarded = with_facts(&mut self.facts, || {
                    for_reader(own, all, fails_itself, stored)
                });
                if split.is_some() || guarded.is_some() {
                    // Cached CTEs keep the guards of their own statement.
                    let mut apart = MySqlEmission::new(false);
                    apart.facts.declared = self.mysql.facts.declared.clone();
                    let all = guarded.as_ref().unwrap_or(all);
                    let apart = with_facts(&mut self.facts, || {
                        render_mysql_statement(own, &self.sources, all, &mut apart)
                    });
                    if fits(&apart) {
                        sql = apart?;
                    }
                }
                if let Some(refusal) = refuse_wide_quantiles(&rows, &self.relations)? {
                    return Err(value_error(refusal.message.as_str().unwrap_or_default()));
                }
                refuse_inexact_decimals(&rows, &self.relations)?;
                refuse_clamped_sums(&rows, &self.relations, digits)?;
                self.window_doubles = adds_window_doubles(&rows, &self.relations)?;
                Ok(sql)
            }
            CheckTarget::Sqlite(Some(constant), _) => Err(value_error(format!(
                "SQLite single-file SQL reads no top-level constant yet, and this file declares constant {constant}"
            ))),
            CheckTarget::Sqlite(None, blocks) => {
                let certain = Certain::new(&self.relations, holds);
                sqlite::guarded(&rows, &certain, true, |rows, relations, early| {
                    let file = File {
                        sources: &self.sources,
                        relations,
                        blocks,
                        unique: &self.mysql.facts.declared.unique,
                        early,
                    };
                    render_check_rows(rows, file)
                })
            }
        }
    }
}

impl<'a> CheckTarget<'a> {
    fn blocks(self) -> &'a FileRelationsIR {
        match self {
            Self::Postgres(blocks) | Self::MySql(_, blocks) | Self::Sqlite(_, blocks) => blocks,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Postgres(_) => "PostgreSQL",
            Self::MySql(..) => "MySQL",
            Self::Sqlite(..) => "SQLite",
        }
    }

    /// `sql` with what a statement of the target pins.
    fn pinned(self, sql: String, needs: mysql_render::MysqlNeeds) -> SqlResultOf<String> {
        match self {
            Self::MySql(..) => mysql_render::hinted(sql, needs),
            _ => Ok(sql),
        }
    }

    fn quote(self, name: &str) -> SqlResultOf<String> {
        match self {
            Self::Postgres(_) => render::quote_identifier(name),
            Self::MySql(..) => mysql_render::quote(name, "identifier"),
            Self::Sqlite(..) => sqlite_render::quote_identifier(name, "identifier"),
        }
    }

    fn text(self, value: &str) -> SqlResultOf<String> {
        let value = StaticValue::Str(value.into());
        match self {
            Self::Postgres(_) => render::render_literal(&value),
            Self::MySql(..) => mysql_render::render_literal(&value),
            Self::Sqlite(..) => sqlite_render::render_literal(&value),
        }
    }

    /// The physical table of `source`.
    fn table(self, source: &SourceIR) -> SqlResultOf<String> {
        match self {
            Self::Postgres(_) => render::quote_qualified_identifier(&_postgres_table_name(source)?),
            Self::MySql(..) => {
                mysql_render::quote_qualified_identifier(&_mysql_table_name(source)?)
            }
            Self::Sqlite(..) => table_name(source),
        }
    }

    fn column(self, alias: &str, field: &str) -> SqlResultOf<String> {
        Ok(format!("{}.{}", self.quote(alias)?, self.quote(field)?))
    }

    /// The value of `field` that the target compares as Pietto's `==` does.
    fn key(self, alias: &str, source: &SourceIR, field: &str) -> SqlResultOf<String> {
        let column = self.column(alias, field)?;
        let known = source
            .row_schema
            .fields
            .iter()
            .find(|item| item.name == field);
        let kind = known.and_then(|item| match item.type_ref.canonical_kind {
            TypeKindIR::Enum => Some("Enum"),
            TypeKindIR::Builtin => Some(item.type_ref.canonical_name.as_str()),
            _ => None,
        });
        match (self, kind) {
            // The column may be of an enum type, which has no collation, or of `citext`, whose
            // operators fold case whatever the collation.
            (Self::Postgres(_), Some("Enum" | "Text")) => {
                Ok(format!("CAST({column} AS text) COLLATE \"C\""))
            }
            (Self::MySql(..), Some("Enum" | "Text")) => {
                Ok(format!("{column} COLLATE utf8mb4_0900_bin"))
            }
            // SQLite stores a civil value as text too.
            (Self::Sqlite(..), Some("Enum" | "Text" | "Date" | "Timestamp")) => {
                Ok(format!("{column} COLLATE BINARY"))
            }
            // MySQL keeps `-0.0` and `0.0` apart in a GROUP BY. With the integer zero an exact
            // number stays exact (`render::FILE_ONE_ZERO`).
            (Self::MySql(..), Some("Float")) => {
                Ok(format!("CASE WHEN {column} = 0 THEN 0 ELSE {column} END"))
            }
            (_, Some("Int" | "Bool" | "Float" | "Bytes"))
            | (
                Self::Postgres(_) | Self::MySql(..),
                Some("Decimal" | "Date" | "Timestamp" | "Instant" | "UUID"),
            ) => Ok(column),
            _ => Err(value_error(format!(
                "{} single-file SQL has no key of field {field}{} yet",
                self.name(),
                known.map_or_else(String::new, |item| format!(
                    " of type {}",
                    item.type_ref.declared_name
                ))
            ))),
        }
    }

    /// The equality of a field of the parent `q` and one of the child `s`, both of one type; MySQL
    /// may compare two columns of other digits as neither is.
    fn equal(self, of: (&SourceIR, &str), child: (&SourceIR, &str)) -> SqlResultOf<String> {
        let (left, right) = (self.key("q", of.0, of.1)?, self.key("s", child.0, child.1)?);
        let test = format!("{left} = {right}");
        let Self::MySql(digits, _) = self else {
            return Ok(test);
        };
        let operand = |(source, field): (&SourceIR, &str)| {
            let fields = &source.row_schema.fields;
            let known = &fields.iter().find(|item| item.name == field)?.type_ref;
            match known.canonical_name.as_str() {
                _ if known.canonical_kind != TypeKindIR::Builtin => None,
                "Decimal" => {
                    let held = digits.get(&(source.name.clone(), field.to_owned()));
                    let digits = held.map(|held| (held.precision, held.scale));
                    Some(Operand::Decimal(digits))
                }
                "Timestamp" | "Instant" => Some(Operand::Timestamp),
                // Its column may be a DECIMAL.
                "Float" => Some(Operand::Any),
                _ => None,
            }
        };
        let form = operand(of).zip(operand(child));
        Ok(match form.map(|(of, child)| pair_test("==", of, child)) {
            Some(PairTest::Bounds) => bounded("==", &test, &left, &right),
            Some(PairTest::Again) => again("==", &test, &test, false),
            Some(PairTest::Stamps) => {
                let [left, right] =
                    [&left, &right].map(|side| format!("CAST({side} AS DATETIME(6))"));
                format!("{test} AND {left} = {right}")
            }
            _ => test,
        })
    }

    /// The count and the rows of `source` where each of `tests` holds.
    fn rows_where(self, source: &SourceIR, tests: &[String]) -> SqlResultOf<(String, String)> {
        self.joined_rows(source, "", tests)
    }

    /// The same with a `join` after the source, whose matches `tests` leave out.
    fn joined_rows(
        self,
        source: &SourceIR,
        join: &str,
        tests: &[String],
    ) -> SqlResultOf<(String, String)> {
        let output = |field: &Arc<RowFieldIR>| {
            let column = self.column("s", &field.name)?;
            Ok(format!("    {column} AS {}", self.quote(&field.name)?))
        };
        let fields =
            (source.row_schema.fields.iter().map(output)).collect::<SqlResultOf<Vec<_>>>()?;
        let tail = format!(
            "FROM {} AS {}{join}\nWHERE {}",
            self.table(source)?,
            self.quote("s")?,
            tests.join(" AND ")
        );
        Ok((
            format!("SELECT COUNT(*) AS {}\n{tail}", self.quote(VIOLATIONS)?),
            format!("SELECT\n{}\n{tail}", fields.join(",\n")),
        ))
    }

    /// Each value of the key `fields` that more than one row of `source` has, and how many have it.
    fn repeated_keys(self, source: &SourceIR, fields: &[String]) -> SqlResultOf<String> {
        let mut outputs = Vec::new();
        let mut present = Vec::new();
        let mut keys = Vec::new();
        for field in fields {
            let key = self.key("s", source, field)?;
            let float = (source.row_schema.fields.iter())
                .find(|item| item.name == *field)
                .is_some_and(|item| {
                    item.type_ref.canonical_kind == TypeKindIR::Builtin
                        && item.type_ref.canonical_name == "Float"
                });
            let zero = render::FILE_ONE_ZERO;
            let shown = match self {
                Self::Postgres(_) if float => format!("{key}{zero}"),
                // A column of a SQLite file may hold a text, which a sum would turn into a number.
                Self::Sqlite(..) if float => {
                    format!("CASE WHEN {key} = 0 THEN {key}{zero} ELSE {key} END")
                }
                // MySQL's key has one zero.
                _ => key.clone(),
            };
            outputs.push(format!("    {shown} AS {}", self.quote(field)?));
            present.push(format!("{} IS NOT NULL", self.column("s", field)?));
            keys.push(format!("    {key}"));
        }
        let mut count = "rows".to_owned();
        while fields.iter().any(|field| casefold(field) == count) {
            count.push('_');
        }
        outputs.push(format!("    COUNT(*) AS {}", self.quote(&count)?));
        let select = match self {
            Self::MySql(..) => mysql_render::MYSQL_GROUPS,
            _ => "SELECT",
        };
        Ok(format!(
            "{select}\n{}\nFROM {} AS {}\nWHERE {}\nGROUP BY\n{}\nHAVING COUNT(*) > 1",
            outputs.join(",\n"),
            self.table(source)?,
            self.quote("s")?,
            present.join(" AND "),
            keys.join(",\n")
        ))
    }

    /// The count of the rows of the statement `rows`.
    fn count_of(self, rows: &str) -> SqlResultOf<String> {
        Ok(format!(
            "SELECT COUNT(*) AS {}\nFROM (\n{rows}\n) AS {}",
            self.quote(VIOLATIONS)?,
            self.quote("d")?
        ))
    }

    /// The same, which holds one SELECT more than `rows`, where the server takes it.
    fn count_within(self, rows: &str) -> SqlResultOf<String> {
        let count = self.count_of(rows)?;
        match server_limit_reason(self.name(), &count) {
            Some(reason) => Err(value_error(reason)),
            None => Ok(count),
        }
    }
}
