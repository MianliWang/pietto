//! `pietto.execution.compile_checks` and `check`: the data rules of a project, compiled for one
//! target and counted in one attempt of a route, over one snapshot of the data.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::sync::Arc;
use std::time::Instant;

use indexmap::{IndexMap, IndexSet};
use pietto_emit::_project::project_check_emission::{
    Carrier, Column, ProjectCheck, ProjectCheckStatement, Table, rows_output,
};
use pietto_emit::_project::project_duckdb_contract::THREADS_DEFAULT;
use pietto_emit::_project::project_duckdb_emission::{
    self as duckdb, DuckDBExecutionFacts, DuckDBSource, DuckDBSourceField,
    prepare_duckdb_live_template,
};
use pietto_emit::_project::project_sql_emission_cli::{ProjectSession, compile_project_checks};
use pietto_emit::_project::project_sqlite_decimals as decimals;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_check_execution::{
    CheckRun, CheckedRule, Counted, RelationColumns, ServerStatement, query_statement,
};
use pietto_exec::_project::project_execution_template::ExecutionTemplate;
use pietto_exec::_project::project_public_execution::live_template;
use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pyvalue::PyStr;

use crate::execution::_duckdb::{self as captured, CapturedStatement};
use crate::execution::_errors::{
    ExecutionError, Failure, Raised, RequestRejected, request_failure,
};
use crate::execution::_handle::{
    _admitted, _arrow_inputs, _handle, _refuse, _remote, _resources, Owner,
};
use crate::execution::_query::{_checked_arguments, CompileQueryError, Template, rejected};
use crate::execution::_sqlite::{
    self as sqlite, RuleStatement, SQLiteExecutionFacts, SQLiteSourceField, SQLiteSourceTable,
    prepare_sqlite_live_template,
};
use crate::py::{Instance, Value};

/// What a rule is, as its result names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckIdentity {
    pub module: PyStr,
    pub name: String,
    pub kind: String,
    pub source: (PyStr, String),
    pub relation: Option<(String, String)>,
    pub columns: Vec<String>,
    /// The names of the values of a violating row.
    pub sample_columns: Vec<String>,
}

/// The rules in the form that the routes of their target run.
#[derive(Debug, Clone)]
enum Rules {
    DuckDB(Vec<CheckedRule<CapturedStatement>>),
    SQLite(Vec<CheckedRule<RuleStatement>>),
    Server {
        /// What an attempt opens with: a plain read, which never runs, and the sources of every
        /// rule.
        carrier: Arc<ExecutionTemplate>,
        rules: Vec<CheckedRule<ServerStatement>>,
    },
}

/// The selected data rules of a project, compiled for one target. Only [`compile_checks`] builds
/// one; it has no bundle.
#[derive(Debug)]
pub struct CompiledChecks {
    pub dialect: String,
    pub identities: Vec<CheckIdentity>,
    rules: Rules,
    /// The installed code that compiled them.
    compatibility: Vec<CompiledValue>,
}

/// What `check()` gives: each rule with what it gave, in the order of the compiled rules.
#[derive(Debug, Clone)]
pub struct CheckReport {
    pub results: Vec<(CheckIdentity, Counted<Failure>)>,
    pub route: String,
    pub seconds: f64,
}

/// `compile_checks`; `None` for `module` and `name` selects every rule of the root package.
/// `frames` is as `compile_query_at`'s.
///
/// # Errors
/// As `compile_query`'s; the failure document is that of the first rule the target refuses.
#[allow(clippy::too_many_arguments)] // compile_checks' arguments, in its order
pub fn compile_checks(
    frames: usize,
    project: &Value,
    module: &Value,
    name: &Value,
    dialect: &Value,
    emission_contract: &Value,
    constants: &[(PyStr, PyStr)],
    supported: &[CompiledValue],
    parses: Option<&mut ProjectSession>,
) -> Result<Arc<CompiledChecks>, CompileQueryError> {
    let selectors = [("module", module), ("name", name)];
    let mut arguments: Vec<_> = (selectors.into_iter())
        .filter(|(_, value)| **value != Value::None)
        .collect();
    arguments.extend([
        ("dialect", dialect),
        ("emission_contract", emission_contract),
    ]);
    _checked_arguments(project, &arguments)?;
    let text = |value: &Value| match value {
        Value::Str(text) => Some(text.clone()),
        _ => None,
    };
    let root = match project {
        Value::PathLike { fspath, .. } => text(fspath),
        project => text(project),
    };
    let (module, name) = (text(module), text(name));
    let family = dialect.text().unwrap_or_default().to_owned();
    let refused = |error: &PlanRaised| {
        let failure = request_failure(&Raised::from(error), true);
        CompileQueryError::RequestRejected(RequestRejected::new(failure))
    };
    pietto_semantic::semantic::type_aliases::with_caller_frames(frames, || {
        // Emission and the live templates check the same immutable plans.
        pietto_project_base::_project::project_verification_scope::entry(|| {
            let compile = |take: &mut dyn FnMut(ProjectCheck)| {
                compile_project_checks(
                    &root.unwrap_or_default(),
                    module.as_ref(),
                    name.as_ref(),
                    &family,
                    &text(emission_contract).unwrap_or_default(),
                    constants,
                    parses,
                    take,
                )
                .map_err(|(rule, found)| rejected(&rule, &Outcome::EmissionOutcome(found), &family))
            };
            let (rules, identities) = rules(compile, &family, supported, &refused)?;
            Ok(Arc::new(CompiledChecks {
                dialect: family.clone(),
                identities,
                rules,
                compatibility: supported.to_vec(),
            }))
        })
    })
}

/// The rules that `compile` hands over, as the routes of the target `family` run them, and what
/// each one is.
fn rules(
    compile: impl FnOnce(&mut dyn FnMut(ProjectCheck)) -> Result<Option<Carrier>, CompileQueryError>,
    family: &str,
    supported: &[CompiledValue],
    refused: &dyn Fn(&PlanRaised) -> CompileQueryError,
) -> Result<(Rules, Vec<CheckIdentity>), CompileQueryError> {
    let live = |outcome: &Outcome| live_template(outcome, supported)?.ok_or_else(unbound);
    match family {
        "duckdb" => {
            let duckdb = |check: &ProjectCheck, statement: &ProjectCheckStatement| {
                Ok(CapturedStatement {
                    facts: duckdb_facts(check, statement, supported)?,
                    query: matches!(statement, ProjectCheckStatement::Query { .. }),
                    places: 0..0,
                })
            };
            let labels = |rows: &CapturedStatement| labels(&rows.facts.result, |found| &found.0);
            let (rules, identities, _) = checked(compile, duckdb, labels, refused)?;
            Ok((Rules::DuckDB(rules), identities))
        }
        "sqlite" => {
            let sqlite = |check: &ProjectCheck, statement: &ProjectCheckStatement| {
                Ok(RuleStatement {
                    facts: sqlite_facts(check, statement, supported)?,
                    query: matches!(statement, ProjectCheckStatement::Query { .. }),
                })
            };
            let labels = |rows: &RuleStatement| labels(&rows.facts.result, |found| &found.0);
            let (rules, identities, _) = checked(compile, sqlite, labels, refused)?;
            Ok((Rules::SQLite(rules), identities))
        }
        _ => {
            let server = |check: &ProjectCheck, statement: &ProjectCheckStatement| match statement {
                ProjectCheckStatement::Query { outcome, .. } => {
                    query_statement(&live(outcome)?, supported)
                }
                ProjectCheckStatement::Fixed(sql, tables) => {
                    fixed_statement(check, statement, sql, tables)
                }
            };
            let labels = |rows: &ServerStatement| labels(&rows.columns, |found| &found.0);
            let (rules, identities, carrier) = checked(compile, server, labels, refused)?;
            let opened = || {
                let carrier = carrier.ok_or_else(unbound)?;
                let mut opened = live(&carrier.query)?;
                let template = Arc::get_mut(&mut opened).ok_or_else(unbound)?;
                template.also_read = carrier.others;
                Ok(opened)
            };
            let carrier = opened().map_err(|error| refused(&error))?;
            Ok((Rules::Server { carrier, rules }, identities))
        }
    }
}

/// The columns that an attempt reads of each relation, each once: those of the counts, and with
/// `samples` those of the rows.
fn relation_columns(rules: &[CheckedRule<ServerStatement>], samples: bool) -> Vec<RelationColumns> {
    let mut found: IndexMap<_, IndexSet<String>> = IndexMap::new();
    for rule in rules {
        for (statement, runs) in [(&rule.count, true), (&rule.rows, samples)] {
            for (relation, columns) in &statement.reads {
                let read = found.entry(relation.clone()).or_default();
                read.extend(columns.iter().filter(|_| runs).cloned());
            }
        }
    }
    (found.into_iter())
        .map(|(relation, columns)| (relation, columns.into_iter().collect()))
        .collect()
}

/// The rules that `compile` hands over, their statements by `statement`, which gives the emission
/// up at once; what each one is, its rows labelled by `labels`; and what `compile` gives.
#[allow(clippy::type_complexity)] // one caller's three parts
fn checked<S>(
    compile: impl FnOnce(&mut dyn FnMut(ProjectCheck)) -> Result<Option<Carrier>, CompileQueryError>,
    statement: impl Fn(&ProjectCheck, &ProjectCheckStatement) -> Result<S, PlanRaised>,
    labels: impl Fn(&S) -> Vec<String>,
    refused: &dyn Fn(&PlanRaised) -> CompileQueryError,
) -> Result<(Vec<CheckedRule<S>>, Vec<CheckIdentity>, Option<Carrier>), CompileQueryError> {
    let mut found = Vec::new();
    let carrier = compile(&mut |check| {
        let statements = statement(&check, &check.count)
            .and_then(|count| Ok((count, statement(&check, &check.rows)?)));
        found.push(statements.map(|(count, rows)| {
            let identity = CheckIdentity {
                module: check.module,
                name: check.name.clone(),
                kind: check.kind.to_owned(),
                source: check.source,
                relation: check.relation,
                columns: check.columns,
                sample_columns: labels(&rows),
            };
            let rule = CheckedRule {
                name: check.name,
                kind: check.kind.to_owned(),
                count,
                rows,
            };
            (rule, identity)
        }));
    })?;
    let found: Vec<_> = (found.into_iter().collect::<Result<_, _>>()).map_err(|e| refused(&e))?;
    let (rules, identities) = found.into_iter().unzip();
    Ok((rules, identities, carrier))
}

fn labels<T>(columns: &[T], of: impl Fn(&T) -> &String) -> Vec<String> {
    columns.iter().map(|column| of(column).clone()).collect()
}

fn unbound() -> PlanRaised {
    PlanRaised::value_error("BINDING_ARTIFACT")
}

/// The outputs of a fixed statement of `check`: the count of its violations; the key and the
/// number of its rows; or each column of the source. The type of each comes from `column`.
fn outputs<T>(
    check: &ProjectCheck,
    statement: &ProjectCheckStatement,
    table: &Table,
    column: impl Fn(usize) -> Result<T, PlanRaised>,
    int: impl Fn() -> T,
) -> Result<Vec<(String, T)>, PlanRaised> {
    if std::ptr::eq(statement, &check.count) {
        return Ok(vec![("violations".to_owned(), int())]);
    }
    if check.kind != "unique" {
        return (table.columns.iter().enumerate())
            .map(|(at, field)| Ok((field.name.clone(), column(at)?)))
            .collect();
    }
    let mut found = Vec::new();
    let mut names = Vec::new();
    for key in &check.columns {
        let at = (table.columns.iter()).position(|field| field.column == *key);
        let at = at.ok_or_else(unbound)?;
        names.push(table.columns[at].name.clone());
        found.push((table.columns[at].name.clone(), column(at)?));
    }
    found.push((rows_output(&names), int()));
    Ok(found)
}

/// A fixed statement on a server's route: it relies on nothing.
fn fixed_statement(
    check: &ProjectCheck,
    statement: &ProjectCheckStatement,
    sql: &str,
    tables: &[(Arc<Table>, Vec<usize>)],
) -> Result<ServerStatement, PlanRaised> {
    let (table, _) = tables.first().ok_or_else(unbound)?;
    let tag = |at: usize| logical_type(&table.columns[at]).map(str::to_owned);
    Ok(ServerStatement {
        sql: sql.to_owned(),
        columns: outputs(check, statement, table, tag, || "Int".to_owned())?,
        relied: Vec::new(),
        reads: (tables.iter())
            .map(|(table, reads)| {
                let columns = reads.iter().map(|&at| table.columns[at].column.clone());
                let relation = (table.namespace.clone(), table.name.clone());
                (relation, columns.collect())
            })
            .collect(),
        evidence: Vec::new(),
    })
}

fn logical_type(column: &Column) -> Result<&'static str, PlanRaised> {
    column.logical_type().ok_or_else(unbound)
}

fn duckdb_facts(
    check: &ProjectCheck,
    statement: &ProjectCheckStatement,
    supported: &[CompiledValue],
) -> Result<Arc<DuckDBExecutionFacts>, PlanRaised> {
    let (sql, tables) = match statement {
        ProjectCheckStatement::Query {
            outcome: Outcome::DuckDBEmission(emission, ast),
            ..
        } => {
            let template = prepare_duckdb_live_template(ast, emission, supported)?;
            return duckdb::execution_facts(ast, &*template.ok_or_else(unbound)?);
        }
        ProjectCheckStatement::Query { .. } => return Err(unbound()),
        ProjectCheckStatement::Fixed(sql, tables) => (sql, tables),
    };
    let field = |number: usize, table: &Table, at: usize| -> Result<_, PlanRaised> {
        let column = &table.columns[at];
        let tag = logical_type(column)?;
        let number = i64::try_from(number).map_err(|_| unbound())?;
        let field = duckdb::source_field(number, &column.column, tag, &column.representation)?;
        // The statement relies on nothing: a NULL is among what it counts.
        Ok(DuckDBSourceField {
            nullable: true,
            ..field
        })
    };
    let mut sources = Vec::new();
    let mut first = 0;
    for (table, reads) in tables {
        let fields = (reads.iter())
            .map(|&at| field(first + at, table, at).map(Arc::new))
            .collect::<Result<_, _>>()?;
        first += table.columns.len();
        sources.push(Arc::new(DuckDBSource {
            key: table.name.clone(),
            fields,
            unique: Vec::new(),
        }));
    }
    let (table, _) = tables.first().ok_or_else(unbound)?;
    let result = outputs(
        check,
        statement,
        table,
        |at| {
            let field = field(at, table, at)?;
            Ok((field.tag, field.nullable, field.decimal))
        },
        || ("Int".to_owned(), false, None),
    )?;
    Ok(Arc::new(DuckDBExecutionFacts {
        sources,
        sql: sql.clone(),
        result: (result.into_iter())
            .map(|(label, (tag, nullable, decimal))| (label, tag, nullable, decimal))
            .collect(),
        elements: Default::default(),
        list_sizes: Vec::new(),
        parameters: Vec::new(),
        placeholders: Vec::new(),
        counts: Vec::new(),
        threads: THREADS_DEFAULT,
    }))
}

fn sqlite_facts(
    check: &ProjectCheck,
    statement: &ProjectCheckStatement,
    supported: &[CompiledValue],
) -> Result<Arc<SQLiteExecutionFacts>, PlanRaised> {
    let (sql, tables) = match statement {
        ProjectCheckStatement::Query { outcome, .. } => {
            let template = prepare_sqlite_live_template(outcome, supported)?;
            let template = Template::SQLite(template.ok_or_else(unbound)?);
            return sqlite::execution_facts(&template);
        }
        ProjectCheckStatement::Fixed(sql, tables) => (sql, tables),
    };
    // A fixed statement relies on no NULL, domain or key, so these fields say nothing of them.
    let sources = (tables.iter()).map(|(table, reads)| {
        let fields = (reads.iter()).map(|&at| {
            let column = &table.columns[at];
            let kind = column.storage().ok_or_else(unbound)?;
            let tag = sqlite::_TAGS.get(kind).ok_or_else(unbound)?;
            Ok(Arc::new(SQLiteSourceField {
                column: column.column.clone(),
                tag: (*tag).to_owned(),
                nullable: true,
                bounds: None,
                max_characters: None,
                decimal: decimals::Storage::of(kind).map(|storage| (storage, 0)),
            }))
        });
        Ok(Arc::new(SQLiteSourceTable {
            name: table.name.clone(),
            fields: fields.collect::<Result<_, PlanRaised>>()?,
            keys: Vec::new(),
        }))
    });
    let sources = sources.collect::<Result<_, PlanRaised>>()?;
    let (table, _) = tables.first().ok_or_else(unbound)?;
    let result = outputs(
        check,
        statement,
        table,
        |at| {
            let column = &table.columns[at];
            let kind = column.storage().ok_or_else(unbound)?;
            if decimals::Storage::of(kind).is_none() {
                return Ok(kind.to_owned());
            }
            let (precision, scale) = column.digits().ok_or_else(unbound)?;
            Ok(format!("{kind}({precision}, {scale})"))
        },
        || "sqlite_integer".to_owned(),
    )?;
    Ok(Arc::new(SQLiteExecutionFacts {
        sources,
        sql: sql.clone(),
        result: (result.into_iter())
            .map(|(label, kind)| (label, kind, true))
            .collect(),
        uses: Vec::new(),
        parameters: Vec::new(),
        counts: Vec::new(),
        joined: false,
        relations: 0,
        recursive_relation: None,
    }))
}

/// `check`: counts the rules of `checks` in one attempt on `route`, and keeps at most `samples`
/// violating rows of each rule.
///
/// # Errors
/// `RequestRejected` in `execute()`'s order, with `samples` after `limits`; `AttemptFailed` for
/// whatever ends the attempt, whose failure names the rule that was running.
#[allow(clippy::too_many_arguments)] // the public function's
pub fn check(
    checks: &CompiledChecks,
    route: &Value,
    access: &Value,
    premise: &Value,
    limits: &Value,
    samples: &Value,
    resources: &Value,
    supported: &[CompiledValue],
) -> Result<CheckReport, ExecutionError> {
    let started = Instant::now();
    let request = |refusal: RequestRejected| ExecutionError::RequestRejected(Arc::new(refusal));
    let (route, limits) =
        _admitted(&checks.dialect, route, access, premise, limits).map_err(request)?;
    // Limits that are none are refused below, in the place where `execute()` refuses them.
    let most = limits.verified().map_or(i64::MAX, |limits| limits.max_rows);
    let samples = (samples.small_int())
        .filter(|samples| *samples <= most)
        .and_then(|samples| usize::try_from(samples).ok())
        .ok_or_else(|| request(_refuse("PIE-R1002", "samples_out_of_range")))?;
    let resources = _resources(route, resources).map_err(request)?;
    if checks.compatibility != supported {
        return Err(request(_refuse("PIE-R1005", "COMPILED_COMPATIBILITY")));
    }
    let refused = |refusal: Box<Failure>| request(RequestRejected::new(*refusal));
    let (counted, owner): (Box<dyn Fn() -> Vec<Counted<Failure>>>, Arc<dyn Owner>) =
        match (&checks.rules, access) {
            (Rules::DuckDB(rules), _) => {
                let inputs = _arrow_inputs(access);
                let attempt =
                    captured::prepare_checks(rules.clone(), &inputs, limits, samples, resources);
                let attempt = Arc::new(attempt.map_err(refused)?);
                let run = attempt.checks.clone();
                (Box::new(move || counted(run.as_deref())), attempt)
            }
            (Rules::SQLite(rules), Value::Object(Instance::SQLiteFileInput(input))) => {
                let attempt = sqlite::prepare_checks(rules.clone(), input, limits, samples);
                let attempt = Arc::new(attempt.map_err(refused)?);
                let run = attempt.checks.clone();
                (Box::new(move || counted(run.as_deref())), attempt)
            }
            (Rules::SQLite(_), _) => {
                return Err(request(_refuse("PIE-R1002", "PUBLIC_ACCESS_TYPE")));
            }
            (Rules::Server { carrier, rules }, _) => {
                let run = Arc::new(CheckRun::new(rules.clone(), samples));
                let mut carrier = ExecutionTemplate::clone(carrier);
                carrier.rule_reads = relation_columns(rules, samples > 0);
                let carrier = &Arc::new(carrier);
                let rules = Some(run.clone());
                let owner = _remote(
                    carrier, route, access, premise, limits, "stable", None, None, supported, rules,
                );
                (
                    Box::new(move || counted(Some(&*run))),
                    owner.map_err(request)?,
                )
            }
        };
    // The attempt of rules ends in its opening, so nothing is left open here.
    _handle(owner, route).__enter__()?;
    Ok(CheckReport {
        results: checks.identities.iter().cloned().zip(counted()).collect(),
        route: route.to_owned(),
        seconds: started.elapsed().as_secs_f64(),
    })
}

fn counted<S>(run: Option<&CheckRun<S, Failure>>) -> Vec<Counted<Failure>> {
    run.map_or_else(Vec::new, CheckRun::counted)
}
