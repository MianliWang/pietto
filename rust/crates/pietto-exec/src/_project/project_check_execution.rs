//! The data rules of a project as one attempt runs them: each rule's count, then, where the caller
//! asks for samples and the count is not 0, the first of its violating rows. Every route runs this
//! loop over its own connection, between its session checks and the end of its transaction.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// A value of a violating row.
pub use pietto_drivers::Value;
use pietto_drivers::value::Tz;
use pietto_emit::_project::project_premise_proof::RelationPremises;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_project_core::ports::{self, PyValue};
use pietto_results::_project::project_result_binding::scalar_name;
use pietto_results::_project::project_result_contract::scalar_fields;
use pietto_results::_project::project_result_output::statement_read_columns;
use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::DecimalValue;

use crate::_project::project_execution::{ExecutionError, Verify, compiled_output, results_raised};
use crate::_project::project_execution_template::{ExecutionTemplate, bind_values};
use crate::_project::project_premise_verification::{
    Ledger, PremiseOwner, relied_premises, verify_relations,
};
use crate::_project::project_sqlite_result::civil;

/// A rule of an attempt; `S` is a statement as the route runs it.
#[derive(Debug, Clone)]
pub struct CheckedRule<S> {
    pub name: String,
    pub kind: String,
    pub count: S,
    pub rows: S,
}

/// What a rule gave; `F` is a failure as the route's caller reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Counted<F> {
    /// `None` where the rule could not be counted: `failure` says why.
    pub violations: Option<i64>,
    pub seconds: f64,
    pub samples: Vec<Vec<Value>>,
    /// The failure of the rule alone: of its count, or of the rows of a rule that has one.
    pub failure: Option<F>,
}

#[derive(Debug)]
struct Progress<F> {
    counted: Vec<Counted<F>>,
    running: bool,
}

/// The rules of one attempt and what they gave so far.
#[derive(Debug)]
pub struct CheckRun<S, F> {
    pub rules: Vec<CheckedRule<S>>,
    /// The most violating rows to keep of each rule.
    pub samples: usize,
    progress: Mutex<Progress<F>>,
}

impl<S, F: Clone> CheckRun<S, F> {
    #[must_use]
    pub fn new(rules: Vec<CheckedRule<S>>, samples: usize) -> Self {
        Self {
            rules,
            samples,
            progress: Mutex::new(Progress {
                counted: Vec::new(),
                running: false,
            }),
        }
    }

    fn progress(&self) -> MutexGuard<'_, Progress<F>> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The name and the kind of the rule that is running, or that ended the attempt.
    #[must_use]
    pub fn running(&self) -> Option<(String, String)> {
        let progress = self.progress();
        let rule = self.rules.get(progress.counted.len())?;
        progress
            .running
            .then(|| (rule.name.clone(), rule.kind.clone()))
    }

    /// What the rules gave, in their order.
    #[must_use]
    pub fn counted(&self) -> Vec<Counted<F>> {
        self.progress().counted.clone()
    }

    /// Runs the rules in order. `read` gives at most so many rows of a statement of a rule, having
    /// verified what the statement relies on; it is `wrong` when a count is not one whole number
    /// that is not negative. `alone` takes an error that is the failure of one
    /// statement, after which the attempt goes on, and gives back one that ends the attempt.
    ///
    /// # Errors
    /// What `alone` gives back; [`Self::running`] then names the rule.
    pub fn run<O: ?Sized, E>(
        &self,
        owner: &mut O,
        mut read: impl FnMut(&mut O, &CheckedRule<S>, &S, usize) -> Result<Vec<Vec<Value>>, E>,
        wrong: impl Fn() -> E,
        mut alone: impl FnMut(&mut O, &CheckedRule<S>, &S, E) -> Result<F, E>,
    ) -> Result<(), E> {
        for rule in &self.rules {
            let started = Instant::now();
            self.progress().running = true;
            let mut failure = None;
            // A second row would show that the statement is not a count.
            let counted = read(owner, rule, &rule.count, 2);
            let violations = match counted.and_then(|rows| whole(&rows).ok_or_else(&wrong)) {
                Ok(violations) => Some(violations),
                Err(error) => {
                    failure = Some(alone(owner, rule, &rule.count, error)?);
                    None
                }
            };
            let mut samples = Vec::new();
            if self.samples > 0 && violations.is_some_and(|violations| violations > 0) {
                match read(owner, rule, &rule.rows, self.samples) {
                    Ok(rows) => samples = rows,
                    Err(error) => failure = Some(alone(owner, rule, &rule.rows, error)?),
                }
            }
            let mut progress = self.progress();
            progress.running = false;
            progress.counted.push(Counted {
                violations,
                seconds: started.elapsed().as_secs_f64(),
                samples,
                failure,
            });
        }
        Ok(())
    }
}

/// The one number, not negative, that a count gives.
fn whole(rows: &[Vec<Value>]) -> Option<i64> {
    let [row] = rows else { return None };
    let [Value::Int(count)] = &row[..] else {
        return None;
    };
    (count.decimal_unlimited().parse().ok()).filter(|count| *count >= 0)
}

/// The columns that the rules read of one relation, by its namespace and name.
pub type RelationColumns = ((String, String), Vec<String>);

/// A statement of a rule on a server's route.
#[derive(Debug, Clone)]
pub struct ServerStatement {
    pub sql: String,
    /// The label and the logical type of each output.
    pub columns: Vec<(String, String)>,
    pub relied: Vec<RelationPremises>,
    pub reads: Vec<RelationColumns>,
    /// How a query's operations can fail on the target, each a requirement's kind and evidence,
    /// which tell its numeric failures apart.
    pub evidence: Vec<(String, String)>,
}

/// The statement of a rule that is a query, from its live template: it holds each literal of the
/// rule's condition, so nothing is bound to it.
///
/// # Errors
/// `BINDING_ARTIFACT` for a template with a slot or a parameter, or a nested output;
/// [`compiled_output`]'s, [`statement_read_columns`]', [`relied_premises`]'.
pub fn query_statement(
    template: &Arc<ExecutionTemplate>,
    supported: &[CompiledValue],
) -> Result<ServerStatement, Raised> {
    let unbound = || Raised::value_error("BINDING_ARTIFACT");
    if !(template.slots.is_empty() && template.parameters.is_empty()) {
        return Err(unbound());
    }
    let binding = bind_values(template, &[], None)?;
    let (output, refinement, program) = compiled_output(&binding, supported)?;
    if refinement.is_some() || program.is_some() {
        return Err(unbound());
    }
    let artifact = template.artifact.fields();
    let columns = scalar_fields(&output.contract).map_err(results_raised)?;
    let columns = columns.iter().map(|field| {
        let kind = field.canonical().ok_or_else(unbound)?;
        Ok((field.label.clone(), scalar_name(kind).to_owned()))
    });
    let reads = statement_read_columns(&output).map_err(results_raised)?;
    let sources = artifact.sources().iter();
    Ok(ServerStatement {
        sql: String::from_utf8(artifact.rendered().sql.clone()).map_err(|_| unbound())?,
        columns: columns.collect::<Result<_, Raised>>()?,
        relied: relied_premises(&template.artifact)?,
        reads: (sources.zip(reads))
            .map(|(source, read)| ((source.namespace.clone(), source.name.clone()), read))
            .collect(),
        evidence: (artifact.evidence().into_iter())
            .map(|(kind, way)| (kind.to_owned(), way.to_owned()))
            .collect(),
    })
}

/// Marks what a failed statement of a PostgreSQL transaction goes back to: a transaction that is
/// READ ONLY loses nothing by it, and keeps its snapshot.
pub const SAVEPOINT: &str = "SAVEPOINT pietto_check";
pub const ROLLBACK_TO_SAVEPOINT: &str = "ROLLBACK TO SAVEPOINT pietto_check";

/// What the rules of `check()` ask of a server route's owner, whose attempt is open.
pub trait CheckOwner: PremiseOwner {
    /// Before the first rule.
    ///
    /// # Errors
    /// The owner's checkpoint, the driver's.
    fn begin_checks(&mut self) -> Result<(), Self::Error>;
    /// The rows of a rule's statement, as [`PremiseOwner::scan`] reads them, of which there are at
    /// most `most`. A value that Python's type does not hold stays as the database gave it.
    ///
    /// # Errors
    /// As [`PremiseOwner::scan`]'s.
    fn check_rows(&mut self, sql: &str, most: usize) -> Result<Vec<Vec<Value>>, Self::Error>;
    /// Whether the attempt goes on after a statement failed: in time, on the same connection, in
    /// the same transaction.
    ///
    /// # Errors
    /// Where it does not.
    fn resume(&mut self) -> Result<(), Self::Error>;
    /// The end of the attempt: COMMIT where the rules ran, else its failure.
    ///
    /// # Errors
    /// What `ran` holds, or what failed at the end.
    fn end_checks(&mut self, ran: Result<(), Self::Error>) -> Result<(), Self::Error>;
}

/// Runs the rules of `run` in the open attempt of `owner`, whose transaction this ends, and
/// verifies just before each statement what it relies on, as `verify` says. `alone` is the
/// failure of an error that a rule may have for itself, else `None`.
///
/// # Errors
/// What ended the attempt.
pub fn run_checks<O: CheckOwner, F: Clone>(
    owner: &mut O,
    run: &CheckRun<ServerStatement, F>,
    verify: Verify,
    alone: impl Fn(&O, &CheckedRule<ServerStatement>, &ServerStatement, &O::Error) -> Option<F>,
) -> Result<(), O::Error> {
    let mut ledger = Ledger::default();
    let ran = owner.begin_checks().and_then(|()| {
        run.run(
            owner,
            |owner, rule, statement, most| {
                verify_relations(owner, &statement.relied, verify, &mut ledger)?;
                let rows = if std::ptr::eq(statement, &rule.count) {
                    owner.check_rows(&statement.sql, most)?
                } else {
                    owner.check_rows(&format!("{} LIMIT {most}", statement.sql), most)?
                };
                Ok((rows.into_iter())
                    .map(|row| {
                        (row.into_iter().zip(&statement.columns))
                            .map(|(value, (_, tag))| sample(tag, value))
                            .collect()
                    })
                    .collect())
            },
            || Raised::from(ExecutionError::new("EXECUTION_METADATA")).into(),
            |owner, rule, statement, error| match alone(owner, rule, statement, &error) {
                Some(failure) if owner.resume().is_ok() => Ok(failure),
                _ => Err(error),
            },
        )
    });
    owner.end_checks(ran)
}

/// `time` as the time in UTC that an `Instant` is.
fn in_utc(time: Datetime) -> Value {
    let utcoffset = Some(0);
    Value::Datetime(Datetime { utcoffset, ..time }, Some(Tz::Utc))
}

/// The time `micros` microseconds after 1970-01-01 00:00:00.
fn after_epoch(micros: i64) -> Option<Datetime> {
    const DAY: i64 = 86_400_000_000;
    let date = Date::from_ordinal(719_163 + micros.div_euclid(DAY))?;
    let rest = u32::try_from(micros.rem_euclid(DAY) / 1_000_000).ok()?;
    Some(Datetime {
        date,
        hour: rest / 3600,
        minute: rest / 60 % 60,
        second: rest % 60,
        microsecond: u32::try_from(micros.rem_euclid(1_000_000)).ok()?,
        utcoffset: None,
    })
}

/// The Python value of a sample of the logical type `tag`, as a result batch gives it. A violating
/// value that the type does not hold stays as the database gave it.
#[must_use]
pub fn sample(tag: &str, value: Value) -> Value {
    let date = |found: ports::Date| Date {
        year: found.year,
        month: found.month,
        day: found.day,
    };
    let found = match (tag, &value) {
        ("Bool", Value::Int(number)) => match number.decimal_unlimited().as_str() {
            "0" => Some(Value::Bool(false)),
            "1" => Some(Value::Bool(true)),
            _ => None,
        },
        ("UUID", Value::Bytes(bytes)) => <[u8; 16]>::try_from(&bytes[..])
            .ok()
            .map(|bytes| Value::Uuid(u128::from_be_bytes(bytes))),
        // PostgreSQL, MySQL and SQLite hold a `Duration` as its microseconds.
        ("Duration", Value::Int(number)) => {
            let count = number.decimal_unlimited().parse::<i64>().ok();
            count.map(|count| Value::timedelta(count.into()))
        }
        // The ADBC driver gives a `numeric` as its text.
        ("Decimal", Value::Str(text)) => DecimalValue::parse(text).ok().map(Value::Decimal),
        ("Instant", Value::Datetime(time, _)) => Some(in_utc(*time)),
        // A SQLite file keeps one as its text or as its microseconds.
        ("Instant", Value::Str(_)) => match sample("Timestamp", value.clone()) {
            Value::Datetime(time, _) => Some(in_utc(time)),
            _ => None,
        },
        ("Instant", Value::Int(number)) => {
            let micros = number.decimal_unlimited().parse().ok();
            micros.and_then(after_epoch).map(in_utc)
        }
        ("Date" | "Timestamp", Value::Str(text)) => {
            match text.as_str().and_then(|text| civil(tag, text)) {
                Some(PyValue::Date(found)) => Some(Value::Date(date(found))),
                Some(PyValue::Datetime(found)) => Some(Value::Datetime(
                    Datetime {
                        date: date(found.date),
                        hour: found.hour,
                        minute: found.minute,
                        second: found.second,
                        microsecond: found.microsecond,
                        utcoffset: None,
                    },
                    None,
                )),
                _ => None,
            }
        }
        _ => None,
    };
    found.unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyvalue::PyInt;

    type Rule = CheckedRule<&'static str>;
    type Answer = Result<Vec<Vec<Value>>, &'static str>;

    fn rule(name: &str) -> Rule {
        CheckedRule {
            name: name.to_owned(),
            kind: "check".to_owned(),
            count: "count",
            rows: "rows",
        }
    }

    fn int(number: i64) -> Value {
        Value::Int(PyInt::from(number))
    }

    /// Runs `rules` over `answer`; an error whose text begins with "own" is a rule's alone.
    fn run(
        rules: &[&str],
        answer: impl Fn(&str, &str) -> Answer,
    ) -> (
        CheckRun<&'static str, String>,
        Vec<String>,
        Result<(), &'static str>,
    ) {
        let run = CheckRun::new(rules.iter().map(|name| rule(name)).collect(), 3);
        let mut calls = Vec::new();
        let ended = run.run(
            &mut calls,
            |calls, rule, statement, most| {
                calls.push(format!("{} {statement} {most}", rule.name));
                answer(&rule.name, statement)
            },
            || "wrong",
            |_, rule, statement, error| match error.strip_prefix("own") {
                Some(_) => Ok(format!("{} {statement}", rule.name)),
                None => Err(error),
            },
        );
        (run, calls, ended)
    }

    #[test]
    fn rows_run_only_for_a_violated_rule_and_a_failure_names_its_rule() {
        let (run, calls, ended) = run(&["a", "b", "c"], |rule, statement| {
            match (rule, statement) {
                ("a", _) => Ok(vec![vec![int(0)]]),
                ("b", "count") => Ok(vec![vec![int(5)]]),
                ("b", _) => Ok(vec![vec![int(7)]]),
                _ => Err("stopped"),
            }
        });
        assert_eq!(ended, Err("stopped"));
        assert_eq!(calls, ["a count 2", "b count 2", "b rows 3", "c count 2"]);
        assert_eq!(run.running(), Some(("c".to_owned(), "check".to_owned())));
        let counted: Vec<_> = (run.counted().into_iter())
            .map(|found| (found.violations, found.samples, found.failure))
            .collect();
        let rows = vec![vec![int(7)]];
        assert_eq!(counted, [(Some(0), vec![], None), (Some(5), rows, None)]);
    }

    #[test]
    fn a_failure_of_one_rule_leaves_the_others_their_counts() {
        let (run, calls, ended) = run(&["a", "b", "c"], |rule, statement| {
            match (rule, statement) {
                ("a", _) => Err("own"),
                ("b", "count") => Ok(vec![vec![int(2)]]),
                ("b", _) => Err("own"),
                _ => Ok(vec![vec![int(0)]]),
            }
        });
        assert_eq!(ended, Ok(()));
        assert_eq!(calls, ["a count 2", "b count 2", "b rows 3", "c count 2"]);
        assert_eq!(run.running(), None);
        let counted: Vec<_> = (run.counted().into_iter())
            .map(|found| (found.violations, found.failure.unwrap_or_default()))
            .collect();
        // A violated rule keeps its count where only its rows fail.
        let expected = [(None, "a count"), (Some(2), "b rows"), (Some(0), "")];
        assert_eq!(
            counted,
            expected.map(|(count, text)| (count, text.to_owned()))
        );
    }

    #[test]
    fn a_count_is_one_whole_number() {
        for rows in [
            vec![],
            vec![vec![]],
            vec![vec![Value::None]],
            vec![vec![int(-1)]],
            vec![vec![int(1)], vec![int(1)]],
        ] {
            let (_, _, ended) = run(&["a"], |_, _| Ok(rows.clone()));
            assert_eq!(ended, Err("wrong"));
        }
    }

    #[test]
    fn a_sample_outside_its_type_stays_as_it_is_stored() {
        let text = |text: &str| Value::Str(text.into());
        assert_eq!(sample("Bool", int(1)), Value::Bool(true));
        assert_eq!(sample("Bool", int(7)), int(7));
        assert_eq!(sample("Date", text("2024-02-30")), text("2024-02-30"));
        assert!(matches!(sample("Date", text("2024-02-29")), Value::Date(_)));
        let short = Value::Bytes(vec![1]);
        assert_eq!(sample("UUID", short.clone()), short);
        assert_eq!(sample("UUID", Value::Bytes(vec![0; 16])), Value::Uuid(0));
        assert_eq!(sample("Text", text("1")), text("1"));
        let before = Value::Timedelta {
            days: -1,
            seconds: 86_399,
            microseconds: 999_999,
        };
        assert_eq!(sample("Duration", int(-1)), before);
        // The three ways in which a database keeps one Instant.
        let naive = sample("Timestamp", text("1969-12-31 23:59:59.999999"));
        let instant = sample("Instant", int(-1));
        assert!(
            matches!(&instant, Value::Datetime(time, Some(Tz::Utc)) if time.utcoffset == Some(0))
        );
        assert_eq!(sample("Instant", naive), instant);
        assert_eq!(
            sample("Instant", text("1969-12-31 23:59:59.999999")),
            instant
        );
        assert_eq!(sample("Instant", int(i64::MAX)), int(i64::MAX));
        assert_eq!(sample("Decimal", text("1.50")).repr(), "Decimal('1.50')");
    }
}
