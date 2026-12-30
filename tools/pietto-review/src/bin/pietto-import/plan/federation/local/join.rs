//! The plan admits one flat SELECT with named inputs and bound references.
//! Compile just a two-input integer equijoin and its ordered projection.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{R, Row, Source};
use crate::plan::columns::simple;
use pietto_import::{
    convert::{plain_table, select_only},
    parse::parsed,
};
use serde_json::{Value, json};
use sqlparser::{
    ast::{BinaryOperator, Expr, Ident, JoinConstraint, JoinOperator, SelectItem, Statement},
    dialect::{Dialect, SQLiteDialect},
    parser::Parser,
    tokenizer::Token,
};

const SHAPE: &str = "federation_operation";
const OUTPUT_ROWS: usize = 4096;

struct Field {
    input: usize,
    position: usize,
}

pub(super) struct Join {
    outer: bool,
    keys: [usize; 2],
    projection: Vec<Field>,
    pub(super) columns: Vec<Value>,
}

fn bare(mut expr: &Expr) -> &Expr {
    while let Expr::Nested(inner) = expr {
        expr = inner;
    }
    expr
}

/// The parser accepts reserved words after AS and can read SQLite's postfix
/// ISNULL as a bare alias. Keep names valid in every supported position.
fn identifier(id: &Ident) -> R<String> {
    const CONTEXTUAL: &str = "cast cross current_date current_time current_timestamp
        full glob indexed inner isnull left like match natural outer raise regexp right";
    let name = simple(id).ok_or(SHAPE)?;
    let Token::Word(word) = Token::make_keyword(&name) else {
        return Err(SHAPE);
    };
    let dialect = SQLiteDialect {};
    if !dialect.is_table_factor(&word.keyword, &mut Parser::new(&dialect))
        || CONTEXTUAL
            .split_ascii_whitespace()
            .any(|token| token == name)
    {
        return Err(SHAPE);
    }
    Ok(name)
}

fn field(expr: &Expr, sources: &[Source<'_>; 2]) -> R<Field> {
    let Expr::CompoundIdentifier(ids) = bare(expr) else {
        return Err(SHAPE);
    };
    let [alias, name] = ids.as_slice() else {
        return Err(SHAPE);
    };
    let name = identifier(name)?;
    // The review has already refused quoted or ambiguous input names.
    let input = sources
        .iter()
        .position(|s| s.alias == alias.value)
        .ok_or(SHAPE)?;
    let position = sources[input]
        .fields
        .iter()
        .position(|f| f["name"] == name)
        .ok_or(SHAPE)?;
    Ok(Field { input, position })
}

pub(super) fn compile(sql: &str, sources: &[Source<'_>; 2]) -> R<Join> {
    parsed(sql, "sqlite", |statements| {
        let [Statement::Query(query)] = statements else {
            return Err(SHAPE);
        };
        let select = select_only(query)?;
        if select.selection.is_some() || select.projection.len() > 16 {
            return Err(SHAPE);
        }
        let [from] = select.from.as_slice() else {
            return Err(SHAPE);
        };
        let [join] = from.joins.as_slice() else {
            return Err(SHAPE);
        };
        for table in [&from.relation, &join.relation] {
            let (name, alias) = plain_table(table)?;
            for part in &name.0 {
                identifier(part.as_ident().ok_or(SHAPE)?)?;
            }
            if let Some(alias) = alias {
                identifier(&alias.name)?;
            }
        }
        use JoinOperator::*;
        let (outer, constraint) = match &join.join_operator {
            Join(c) | Inner(c) => (false, c),
            Left(c) | LeftOuter(c) => (true, c),
            _ => return Err(SHAPE),
        };
        let JoinConstraint::On(expr) = constraint else {
            return Err(SHAPE);
        };
        let Expr::BinaryOp {
            left,
            op: BinaryOperator::Eq,
            right,
        } = bare(expr)
        else {
            return Err(SHAPE);
        };
        let a = field(left, sources)?;
        let b = field(right, sources)?;
        let keys = match (a.input, b.input) {
            (0, 1) => [a.position, b.position],
            (1, 0) => [b.position, a.position],
            _ => return Err(SHAPE),
        };
        let mut projection = Vec::new();
        let mut columns = Vec::new();
        for item in &select.projection {
            let (expr, label) = match item {
                SelectItem::UnnamedExpr(expr) => (expr, None),
                SelectItem::ExprWithAlias { expr, alias } => (expr, Some(identifier(alias)?)),
                _ => return Err(SHAPE),
            };
            let column = field(expr, sources)?;
            let source = &sources[column.input].fields[column.position];
            let name = label.map_or_else(|| source["name"].clone(), Value::String);
            let nullable = source["nullable"] == true || (outer && column.input == 1);
            columns.push(
                json!({"name":name,"input":column.input,"position":column.position,
                "type":"bigint","nullable":nullable}),
            );
            projection.push(column);
        }
        Ok(self::Join {
            outer,
            keys,
            projection,
            columns,
        })
    })
}

impl Join {
    /// Each side has at most 256 rows. Preserve every duplicate and pad an
    /// unmatched left row once, including when its join key is NULL.
    pub(super) fn evaluate(&self, left: &[Row], right: &[Row]) -> R<Vec<Row>> {
        let mut rows = Vec::new();
        for a in left {
            let mut emit = |b: Option<&Row>| -> R<()> {
                if rows.len() >= OUTPUT_ROWS {
                    return Err("federation_rows");
                }
                // Each decoded row has exactly its verified source width.
                rows.push(
                    self.projection
                        .iter()
                        .map(|field| {
                            if field.input == 0 {
                                a[field.position]
                            } else {
                                b.and_then(|row| row[field.position])
                            }
                        })
                        .collect(),
                );
                Ok(())
            };
            let mut matched = false;
            if let Some(key) = a[self.keys[0]] {
                for b in right {
                    if b[self.keys[1]] == Some(key) {
                        matched = true;
                        emit(Some(b))?;
                    }
                }
            }
            if self.outer && !matched {
                emit(None)?;
            }
        }
        Ok(rows)
    }
}
