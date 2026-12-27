//! Helpers of this lane's ports beyond l5fx-emit's kit (`tests/forge/mod.rs`).

use pyvalue::json::Value;

use crate::forge::{Case, document, field, text};

/// `numeric_blockers(outcome)`: the public blockers as (code, detail, line, column).
pub fn numeric_blockers(case: &Case) -> Vec<(String, String, i64, i64)> {
    let public = document(case);
    let Value::Array(blockers) = field(&public, "blockers") else {
        panic!("blockers")
    };
    let int = |value: &Value| match value {
        Value::Int(value) => value.decimal_unlimited().parse::<i64>().expect("an int"),
        _ => panic!("not an int: {value:?}"),
    };
    (blockers.iter())
        .map(|blocker| {
            let location = field(blocker, "location");
            (
                text(field(blocker, "code")),
                text(field(field(blocker, "subject"), "detail")),
                int(field(location, "line")),
                int(field(location, "column")),
            )
        })
        .collect()
}

pub fn numeric(rows: &[(&str, &str, i64, i64)]) -> Vec<(String, String, i64, i64)> {
    (rows.iter())
        .map(|(code, detail, line, column)| ((*code).into(), (*detail).into(), *line, *column))
        .collect()
}

/// `(document["status"], [(b["code"], b["subject"]["detail"]) for b in document["blockers"]])`.
pub fn status_and_blockers(document: &Value) -> (String, Vec<(String, String)>) {
    let Value::Array(blockers) = field(document, "blockers") else {
        panic!("blockers")
    };
    let blockers = (blockers.iter())
        .map(|b| {
            (
                text(field(b, "code")),
                text(field(field(b, "subject"), "detail")),
            )
        })
        .collect();
    (text(field(document, "status")), blockers)
}

// ---- `forge-hooks` spies: Python's recording monkeypatches (`numeric_law_inputs` and the
// tests' own `calls.append(args) or law(*args)`). ----

use std::cell::RefCell;

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::forge_hooks::{Patch, patch};
use pietto_emit::_project::project_sql_emission_rows::{Problem, RowValue};
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as PlanExpr;

use crate::forge::{Record, build_case};

/// What the spied laws were handed, call by call.
#[derive(Default)]
pub struct Seen {
    /// `rows.mysql_checked_cell(plan, expression, values)`.
    pub checked_cell: Vec<(PlanExpr, Vec<RowValue>)>,
    /// Every value `rows._operands` built.
    pub operands: Vec<RowValue>,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::default();
}

fn record(write: impl FnOnce(&mut Seen)) {
    SEEN.with(|seen| write(&mut seen.borrow_mut()));
}

type CellLaw = fn(&Ast, &ProjectSQLPlan, &PlanExpr, &[RowValue]);

/// `build()` with every spy installed, and what the laws saw.
pub fn spying<T>(build: impl FnOnce() -> T) -> (T, Seen) {
    SEEN.with(|seen| *seen.borrow_mut() = Seen::default());
    let spies: [Patch; 2] = [
        patch::<CellLaw>("rows.mysql_checked_cell", |_, _, expression, values| {
            record(|seen| {
                seen.checked_cell
                    .push((expression.clone(), values.to_vec()))
            });
        }),
        patch::<fn(&Result<Vec<RowValue>, Problem>)>("rows._operands", |values| {
            if let Ok(values) = values {
                record(|seen| seen.operands.extend(values.iter().cloned()));
            }
        }),
    ];
    let built = build();
    drop(spies);
    (
        built,
        SEEN.with(|seen| std::mem::take(&mut *seen.borrow_mut())),
    )
}

/// `probe.numeric_law_inputs` (and `grouping_world` under a spy): the case, VERIFIED, and what
/// the laws saw while it emitted.
pub fn law_inputs(record: &Record) -> (crate::forge::Case, Seen) {
    let (case, seen) = spying(|| build_case(record));
    assert_eq!(
        case.outcome.status, "VERIFIED",
        "{:?}",
        case.outcome.blockers
    );
    (case, seen)
}

// ---- `graft!` for the plan records these ports edit (the kit's `Graft`, its listing shape). ----

macro_rules! graftable_here {
    ($($ty:path { $($field:ident),* $(,)? })*) => {$(
        impl crate::forge::Graft for $ty {
            fn forge_copy(&self) -> Self {
                Self { $($field: self.$field.clone()),* }
            }
        }
    )*};
}

graftable_here! {
    pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock { r#ref, definition, position, kind, predecessor, inputs, exports, selected, operators, boundary }
    pietto_plan::_project::project_sql_plan::ProjectSQLBoundary { r#ref, r#use, reason }
    pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpressionSite { r#ref, owner, block, role, ordinal, occurrence, input_schema, let_scope, let_prefix, evidence, references }
    pietto_plan::_project::project_sql_plan_expressions::ProjectSQLBinary { r#ref, site, value_type, expression, left, right }
    pietto_plan::_project::project_sql_plan_expressions::ProjectSQLReference { r#ref, site, value_type, expression, reference, port, symbol }
    pietto_emit::_project::project_sql_emission_rows::SQLStageReference { original, port, column, realization, scope }
}
