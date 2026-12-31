//! The items of a GROUP BY: plain keys, and the forms that add subtotals and totals.
use std::collections::BTreeSet;

use pietto_semantic::semantic::grouping_sets::{Item, expanded};
use sqlparser::ast::{Expr, FunctionArgExpr, Spanned};
use sqlparser::tokenizer::Span;

use super::{Kind, Listed, Mapper, NO_RULE, Scope, Shown, Term, inner, refuse, strip};
use crate::refusal::{At, Located, Refusal};

/// A key of a query with groups, as written and as Pietto names it, and the columns that an
/// expression among them reads.
pub(super) type GroupKey = (Expr, Term, Vec<String>);

/// The word of an item and its key lists. A plain key has no word and is the one key of its list.
type Lists<'e> = (&'static str, Vec<Vec<&'e Expr>>);

/// A key as [`written`], and the output that it names by a position or a label.
type Spelled = (String, Option<usize>);

#[derive(Default)]
pub(super) struct Groups {
    pub(super) keys: Vec<GroupKey>,
    /// Each of the `keys` as the GROUP BY has it.
    spelled: Vec<Spelled>,
    /// An item adds subtotals or a total.
    pub(super) several: bool,
    /// One of the sets is `()`, whose row stands there without input too.
    pub(super) total: bool,
}

/// `ROLLUP(a, b)`, `CUBE(a, b)` and `GROUPING SETS ((a, b), (a), ())` as they stand. Several keys
/// in one step, as in `ROLLUP((a, b), c)`, have no form in Pietto: their sets are written out.
fn lists(item: &Expr) -> Located<Lists<'_>> {
    let (word, steps) = match item {
        Expr::GroupingSets(sets) => ("grouping sets", sets),
        Expr::Rollup(steps) => ("rollup", steps),
        Expr::Cube(steps) => ("cube", steps),
        key => return Ok(("", vec![vec![key]])),
    };
    let nested = |key: &&Expr| {
        let name = |f: &str| f.eq_ignore_ascii_case("rollup") || f.eq_ignore_ascii_case("cube");
        matches!(key, Expr::Function(f) if name(&f.name.to_string()))
    };
    if let Some(key) = steps.iter().flatten().find(nested) {
        return refuse("sql_sets").at(key, "grouping set within another");
    }
    let places: Vec<usize> = (0..steps.len()).collect();
    let sets = match word {
        "grouping sets" => places.into_iter().map(|step| vec![step]).collect(),
        _ if steps.iter().all(|step| step.len() == 1) => vec![places],
        "rollup" => several(Item::Rollup(places))?,
        _ => several(Item::Cube(places))?,
    };
    let word = if sets.len() == 1 {
        word
    } else {
        "grouping sets"
    };
    let keys = |set: Vec<usize>| {
        set.iter()
            .filter_map(|at| steps.get(*at))
            .flatten()
            .collect()
    };
    Ok((word, sets.into_iter().map(keys).collect()))
}

/// A key as the GROUP BY has it, but for the letters, quotes and parentheses that DuckDB leaves out
/// of account.
fn written(key: &Expr) -> String {
    (key.to_string().replace(['(', ')', '"'], "")).to_lowercase()
}

/// The value of a cast. PostgreSQL has none to the type that a value has.
fn uncast(expr: &Expr) -> &Expr {
    match inner(expr) {
        Expr::Cast { expr, .. } => uncast(expr),
        expr => expr,
    }
}

fn several(item: Item) -> Located<Vec<Vec<usize>>> {
    let many = |_| Refusal::from("sql_sets").at_span(Span::empty(), "GROUP BY of over 256 sets");
    expanded(&[item]).map_err(many)
}

impl Mapper<'_> {
    /// The keys of a GROUP BY. Their texts go to `names`, and the `let` of an expression to `lets`.
    /// `rolled` is the place of the keys that MySQL's `WITH ROLLUP` follows.
    pub(super) fn groups<'e>(
        &mut self,
        (keys, rolled): (&'e [Expr], Option<Span>),
        scope: &Scope<'_>,
        outputs: (&[Listed<'_, 'e>], &[Shown]),
        (names, lets): (&mut Vec<String>, &mut Vec<String>),
    ) -> Located<Groups> {
        let items: Vec<(Span, Located<Lists<'e>>)> = match rolled {
            Some(span) => vec![(span, Ok(("rollup", vec![keys.iter().collect()])))],
            None => keys.iter().map(|key| (key.span(), lists(key))).collect(),
        };
        let mut made = Groups {
            several: items.iter().any(|(_, i)| !matches!(i, Ok(("", _)))),
            total: !items.is_empty(),
            ..Groups::default()
        };
        // The names of the keys that every set has.
        let mut fixed = BTreeSet::new();
        for (span, item) in items {
            let before = self.gaps;
            let (word, lists) = match item {
                // No set has a key, and the parser keeps no place of it.
                Ok((_, lists)) if lists.iter().all(Vec::is_empty) => {
                    let refusal = Refusal::from(NO_RULE).at_span(span, "GROUP BY ()");
                    names.push(self.gap(refusal, before));
                    continue;
                }
                Ok(item) => item,
                Err(refusal) => {
                    names.push(self.gap(refusal.at_span(span, "grouping set"), before));
                    continue;
                }
            };
            let form = match word {
                "" => None,
                _ => Some(self.open("M29", "grouping set", span)?),
            };
            // server fault: rollup-of-one-row-in-a-derived-table
            if let Some(at) = form
                && rolled.is_some()
                && rolled != self.top_group
            {
                self.premise(at, "rollup_values", "a subtotal query used as a relation");
            }
            let mut read: Vec<(&Expr, String)> = Vec::new();
            let mut sets: Vec<Vec<String>> = Vec::new();
            for list in &lists {
                let mut set = Vec::new();
                for key in list {
                    // A key of several sets that the SQL has once.
                    let again = read.iter().find(|(node, _)| std::ptr::eq(*node, *key));
                    if let Some((_, text)) = again {
                        set.push(strip(text));
                        continue;
                    }
                    let text = self.key_text(key, scope, outputs, lets, &mut made);
                    read.push((key, text.clone()));
                    set.push(text);
                }
                sets.push(set);
            }
            if !matches!(word, "rollup" | "cube") {
                made.total &= sets.iter().any(Vec::is_empty);
                let mut each = (sets.iter()).map(|set| set.iter().map(|key| strip(key)).collect());
                let first: BTreeSet<String> = each.next().unwrap_or_default();
                fixed.extend(each.fold(first, |all, set| &all & &set));
            }
            let sets: Vec<String> = sets.iter().map(|set| set.join(", ")).collect();
            let text = match word {
                "grouping sets" => format!("{word}(({}))", sets.join("), (")),
                "" => sets.concat(),
                _ => format!("{word}({})", sets.concat()),
            };
            names.push(match form {
                Some(at) => self.mark(at, &text),
                None => text,
            });
        }
        for (_, value, _) in &mut made.keys {
            value.nullable |= !fixed.contains(&strip(&value.text));
        }
        Ok(made)
    }

    /// The text of one key, which joins those of `made`.
    fn key_text<'e>(
        &mut self,
        key: &'e Expr,
        scope: &Scope<'_>,
        outputs: (&[Listed<'_, 'e>], &[Shown]),
        lets: &mut Vec<String>,
        made: &mut Groups,
    ) -> String {
        let (before, reads) = (self.gaps, self.columns.len());
        let known = made.several.then_some(made.keys.as_slice());
        match self
            .group_key(key, scope, outputs, (lets, known))
            .at(key, "GROUP BY item")
        {
            Ok((expr, value, text)) => {
                let named = |(_, e, _, _): &Listed<'_, '_>| std::ptr::eq(inner(e), expr);
                let own = (written(key), outputs.0.iter().position(named));
                let again = (made.keys.iter().zip(&made.spelled))
                    .find(|((_, known, _), _)| strip(&known.text) == strip(&value.text));
                if made.several
                    && value.kind != Kind::Gap
                    && again
                        .is_some_and(|(_, first)| self.apart(expr, [first, &own], outputs.0, scope))
                {
                    let refusal = Refusal::from("sql_ungrouped");
                    let refusal = refusal.at_span(key.span(), "ambiguous subtotal key");
                    return self.gap(refusal, before);
                }
                made.spelled.push(own);
                let column = matches!(expr, Expr::Identifier(_) | Expr::CompoundIdentifier(_));
                let reads = if column {
                    Vec::new()
                } else {
                    self.columns.split_off(reads)
                };
                made.keys.push((expr.clone(), value, reads));
                text
            }
            Err(refusal) => self.gap(refusal, before),
        }
    }

    /// Whether the engine can take the key `expr` in a second spelling for a key of its own, NULL
    /// where the first one groups. DuckDB does so for each other text. PostgreSQL groups by an output:
    /// that of the position or the label, or the first one that shows the key, also in a cast that
    /// changes nothing.
    fn apart(
        &self,
        expr: &Expr,
        [(first, one), (second, two)]: [&Spelled; 2],
        outputs: &[Listed<'_, '_>],
        scope: &Scope<'_>,
    ) -> bool {
        match self.dialect {
            _ if first == second => false,
            "duckdb" => true,
            "postgres" if one.is_some() || two.is_some() => {
                let shown = |(_, e, _, _): &Listed<'_, '_>| self.repeats(expr, e, scope);
                let cast =
                    |(_, e, _, _): &Listed<'_, '_>| self.repeats(uncast(expr), uncast(e), scope);
                let shown = outputs.iter().position(shown);
                let unsure = one.is_none() || two.is_none();
                one.or(shown) != two.or(shown) || unsure && shown != outputs.iter().position(cast)
            }
            _ => false,
        }
    }

    /// `GROUPING(a, b)`, whose first key has the highest bit in Pietto too.
    pub(super) fn grouping(
        &mut self,
        keys: &[&FunctionArgExpr],
        scope: &Scope<'_>,
    ) -> Located<Term> {
        let mut names = Vec::new();
        for key in keys {
            let FunctionArgExpr::Expr(key) = key else {
                return refuse(NO_RULE);
            };
            let in_having = self.dialect == "mysql" && !scope.rolled;
            if (in_having
                && !matches!(
                    inner(key),
                    Expr::Identifier(_) | Expr::CompoundIdentifier(_)
                ))
                || (self.key(inner(key), scope).is_none() && !scope.unknown_key)
            {
                return refuse("sql_ungrouped").at(key, "GROUPING argument");
            }
            names.push(self.expr(key, scope, super::Place::Group).text);
        }
        let text = format!("grouping_id({})", names.join(", "));
        Ok(Term::new(text, super::ATOM, Kind::Int))
    }
}

impl Mapper<'_> {
    /// The server can fold another expression to a key, e.g. a + (2 - 1) to a + 1.
    /// If it does, recomputing it from a in a subtotal reads the wrong row. After exact
    /// matches, decline the same operation on a common input, also between keys.
    pub(super) fn unambiguous(
        &self,
        expr: &Expr,
        keys: &[GroupKey],
        scope: &Scope<'_>,
    ) -> Located<()> {
        use sqlparser::ast::{BinaryOperator as B, UnaryOperator as U};
        let test = |e: &Expr| {
            matches!(
                e,
                Expr::UnaryOp { op: U::Not, .. }
                    | Expr::BinaryOp {
                        op: B::Eq | B::NotEq | B::Lt | B::Gt | B::LtEq | B::GtEq | B::And | B::Or,
                        ..
                    }
                    | Expr::IsNull(_)
                    | Expr::IsNotNull(_)
                    | Expr::In { .. }
                    | Expr::Between { .. }
                    | Expr::Like { .. }
            )
        };
        let column = |e: &Expr| matches!(e, Expr::Identifier(_) | Expr::CompoundIdentifier(_));
        let identity = |e: &Expr| match e {
            Expr::Cast { .. } | Expr::UnaryOp { op: U::Plus, .. } => true,
            Expr::Case {
                conditions,
                operand: None,
                ..
            } => conditions.iter().any(|when| {
                let mut fields = Vec::new();
                collect(&when.condition, &mut fields);
                fields.is_empty()
            }),
            _ => false,
        };
        let collapses = |expr: &Expr, field: &Expr| {
            identity(expr)
                || self.dialect == "postgres"
                    && test(expr)
                    && matches!(self.lookup_in(field,scope), Ok(Some((_,c))) if c.kind == Kind::Bool)
        };
        let similar = |key: &Expr| match (key, expr) {
            // While declaring keys a cast or Boolean test can stand for the column itself.
            _ if column(key) || column(expr) => {
                scope.groups.is_empty() && (collapses(key, expr) || collapses(expr, key))
            }
            _ if test(key) && test(expr) || identity(key) || identity(expr) => true,
            (Expr::BinaryOp { op: a, .. }, Expr::BinaryOp { op: b, .. }) => a == b,
            (Expr::Function(a), Expr::Function(b)) => {
                a.name.to_string().eq_ignore_ascii_case(&b.name.to_string())
            }
            (Expr::Extract { field: a, .. }, Expr::Extract { field: b, .. }) => a == b,
            _ => std::mem::discriminant(key) == std::mem::discriminant(expr),
        };
        let mut columns = Vec::new();
        fn collect<'e>(e: &'e Expr, columns: &mut Vec<&'e Expr>) {
            if matches!(e, Expr::Identifier(_) | Expr::CompoundIdentifier(_)) {
                columns.push(e);
            } else if let Some(parts) = super::operands(e) {
                for part in parts {
                    collect(part, columns);
                }
            }
        }
        for (key, ..) in keys.iter().filter(|(key, ..)| similar(key)) {
            if columns.is_empty() {
                if super::aggregated(expr) == Some(true) {
                    break;
                }
                collect(expr, &mut columns);
                if columns.is_empty() {
                    break;
                }
            }
            let mut fields = Vec::new();
            collect(key, &mut fields);
            if fields
                .iter()
                .any(|f| columns.iter().any(|c| self.repeats(f, c, scope)))
            {
                return refuse("sql_ungrouped").at(expr, "ambiguous subtotal key");
            }
        }
        Ok(())
    }

    /// A subtotal can omit a column but keep an expression of it. In that row the key
    /// must be read as a whole, even under different parentheses or qualification.
    pub(super) fn repeats(&self, key: &Expr, read: &Expr, scope: &Scope<'_>) -> bool {
        use sqlparser::ast::{Function, FunctionArg, FunctionArguments, InTarget};
        let (key, read) = (inner(key), inner(read));
        if key == read {
            return true;
        }
        let plain = |f: &Function| {
            matches!(&f.args, FunctionArguments::List(list)
                if list.duplicate_treatment.is_none() && list.clauses.is_empty()
                && list.args.iter().all(|a| matches!(a, FunctionArg::Unnamed(FunctionArgExpr::Expr(_)))))
                && f.over.is_none()
                && f.filter.is_none()
                && !f.uses_odbc_syntax
                && f.within_group.is_empty()
                && f.null_treatment.is_none()
                && matches!(f.parameters, FunctionArguments::None)
        };
        let same = match (key, read) {
            (Expr::Identifier(_) | Expr::CompoundIdentifier(_), _) => {
                let Ok(Some((table, field))) = self.lookup_in(key, scope) else {
                    return false;
                };
                return matches!(self.lookup_in(read, scope), Ok(Some((t, f))) if std::ptr::eq(table,t) && std::ptr::eq(field,f));
            }
            (Expr::BinaryOp { op: a, .. }, Expr::BinaryOp { op: b, .. }) => a == b,
            (Expr::UnaryOp { op: a, .. }, Expr::UnaryOp { op: b, .. }) => a == b,
            (Expr::IsNull(_), Expr::IsNull(_)) | (Expr::IsNotNull(_), Expr::IsNotNull(_)) => true,
            (Expr::Function(a), Expr::Function(b)) => {
                plain(a) && plain(b) && a.name.to_string().eq_ignore_ascii_case(&b.name.to_string())
            }
            (
                Expr::Case {
                    operand: a,
                    else_result: x,
                    ..
                },
                Expr::Case {
                    operand: b,
                    else_result: y,
                    ..
                },
            ) => a.is_some() == b.is_some() && x.is_some() == y.is_some(),
            (Expr::Between { negated: a, .. }, Expr::Between { negated: b, .. }) => a == b,
            (
                Expr::In {
                    negated: a,
                    target: InTarget::List(_),
                    ..
                },
                Expr::In {
                    negated: b,
                    target: InTarget::List(_),
                    ..
                },
            ) => a == b,
            (
                Expr::Like {
                    negated: a,
                    any: false,
                    escape_char: x,
                    ..
                },
                Expr::Like {
                    negated: b,
                    any: false,
                    escape_char: y,
                    ..
                },
            ) => a == b && x == y,
            (
                Expr::Cast {
                    data_type: a,
                    format: None,
                    ..
                },
                Expr::Cast {
                    data_type: b,
                    format: None,
                    ..
                },
            ) => a == b,
            (Expr::Extract { field: a, .. }, Expr::Extract { field: b, .. }) => a == b,
            (
                Expr::Trim {
                    trim_where: a,
                    trim_what: None,
                    trim_characters: None,
                    ..
                },
                Expr::Trim {
                    trim_where: b,
                    trim_what: None,
                    trim_characters: None,
                    ..
                },
            ) => a == b,
            (
                Expr::Substring {
                    substring_from: a,
                    substring_for: x,
                    shorthand: m,
                    special: from,
                    ..
                },
                Expr::Substring {
                    substring_from: b,
                    substring_for: y,
                    shorthand: n,
                    special: other,
                    ..
                },
            ) => a == b && x == y && m == n && from == other,
            _ => false,
        };
        if !same {
            return false;
        }
        let (Some(a), Some(b)) = (super::operands(key), super::operands(read)) else {
            return false;
        };
        a.len() == b.len() && a.into_iter().zip(b).all(|(k, e)| self.repeats(k, e, scope))
    }
}
