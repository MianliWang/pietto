//! native: the equalities of a Text with a constant that the statement of a MySQL project writes as a
//! list, for its renderer and its verifier.
//!
//! MySQL can compare such a constant with another one of the statement by the collation of the column
//! (`pietto_sql::sql::mysql_texts::Standing`). It puts none into a list, and an index of the column
//! serves `s IN ('a', NULL)` as well.
// server fault: constants-compared-by-the-collation-of-a-column
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::mutable_key_type)] // plan objects hash by identity, not by interior state

use std::collections::HashSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_sql::sql::mysql_texts::{Standing, alike_among};
use pietto_sql::sql::mysql_zeros::{Kept, ZeroTest};

use super::project_sql_emission_ast::{
    Producer, Unit, ValueRoot, inline_body, inline_values, row_value_roots,
};
use super::project_sql_emission_captured::is_equality;
use super::project_sql_emission_rows::{self as rows, RowValue, SQLOperation};

/// The equalities in an AND below an OR whose text a collation can hold equal to that of another
/// equality of the statement, each beside a value whose own collation is not the binary one.
pub(super) fn listed_texts(ast: &Ast, units: &[Unit]) -> HashSet<Arc<SQLOperation>> {
    let (mut texts, mut arms) = (HashSet::new(), Vec::new());
    let mut pending: Vec<_> = (row_value_roots(units).into_iter())
        .filter_map(|root| match root {
            ValueRoot::Value(value) | ValueRoot::Again(value) => Some((value, Standing::TOP)),
            ValueRoot::Window(_) => None,
        })
        .collect();
    while let Some((value, stands)) = pending.pop() {
        let mut parts = |of: &[RowValue], stands: Standing| {
            pending.extend(of.iter().map(|part| (part.clone(), stands)));
        };
        match &value {
            RowValue::SQLOperation(operation) => {
                if let Some(text) = compared_text(ast, operation) {
                    let text: Arc<str> = text.into();
                    texts.insert(text.clone());
                    arms.extend(stands.in_arm().then(|| (operation.clone(), text)));
                }
                let stands = match operation.kind.as_str() {
                    "not" => stands.within("not"),
                    "logical" => stands.within(operation.original.operator(ast).unwrap_or("")),
                    _ => Standing::TOP,
                };
                parts(&operation.operands, stands);
            }
            RowValue::SQLBlockRead(read) => {
                parts(&read.operands, Standing::TOP);
                parts(read.predicate.as_slice(), Standing::TOP);
                if let Producer::Unit(unit) = &read.target.producer
                    && inline_body(unit)
                {
                    parts(&inline_values(unit), Standing::TOP);
                }
            }
            RowValue::SQLListOperation(list) => parts(&list.operands, Standing::TOP),
            _ => {}
        }
    }
    let alike = alike_among(texts);
    arms.retain(|(_, text)| alike.contains(text));
    arms.into_iter().map(|(operation, _)| operation).collect()
}

/// The text with which an equality, or a range of that text alone, compares such a value.
fn compared_text(ast: &Ast, test: &SQLOperation) -> Option<String> {
    let text = |value: &RowValue| {
        let written = (!rows::mysql_reads_slot(value)).then_some(value);
        written.and_then(|value| rows::literal_text(ast, value))
    };
    let own = |value: &RowValue| rows::own_collation(&rows::realization_of(ast, value, "mysql"));
    match (test.kind.as_str(), test.operands.as_slice()) {
        ("between", [value, low, high]) if own(value) => {
            text(low).filter(|low| text(high).as_ref() == Some(low))
        }
        (_, [left, right]) if is_equality(ast, test, true) || is_equality(ast, test, false) => {
            let (value, text) = match text(left) {
                Some(text) => (right, text),
                None => (left, text(right)?),
            };
            own(value).then_some(text)
        }
        _ => None,
    }
}

/// How one of the `listed` equalities is written where rows are `kept`, None for any other value and
/// where MySQL makes no equality of it. Where the two texts differ a list with NULL is NULL, which keeps
/// no row either.
pub(super) fn text_test(
    ast: &Ast,
    listed: &HashSet<Arc<SQLOperation>>,
    test: &SQLOperation,
    kept: Kept,
) -> Option<ZeroTest> {
    let holds = match kept {
        Kept::True => true,
        Kept::False => false,
        Kept::Any => return None,
    };
    if !listed.contains(test) {
        return None;
    }
    match test.operands.as_slice() {
        [left, _] if is_equality(ast, test, holds) => Some(ZeroTest::Listed {
            reversed: matches!(left, RowValue::SQLAnchor(_)),
        }),
        [_, _, _] if holds => Some(ZeroTest::Bounds),
        _ => None,
    }
}
