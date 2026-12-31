#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: the outputs of a MySQL file that are always None, which have no type.
//!
//! MySQL has to give such a column a type where it stores its relation, and takes a binary text:
//! `coalesce(k, id)` then is a text too, and compares as a binary64. It computes `-NULL` and
//! `NULL + NULL` in binary64 as well. NULL itself takes the type of what stands beside it, so that
//! is what a value reads there, and the value has the type of its other parts. That can be a Timestamp
//! where the analysis took a Date: an argument of `add_months` that it does not know is one for it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    BetweenIR, BinaryIR, ComparisonIR, ExpressionIR, LiteralIR, NullabilityIR, RelationIR,
    StaticValue, SymbolId, TypeKindIR, TypeRefIR,
};
use pietto_semantic::semantic::decimal_quotients;
use pietto_semantic::semantic::decimal_types::{self, DecimalType, Digits};

use crate::sql::decimals;
use crate::sql::expressions::{_signed_int_literal, is_untyped_null};
use crate::sql::mysql_ctes::map_expressions;
use crate::sql::mysql_expressions::{column, is_builtin, number_literal};
use crate::sql::relations::{Relations, after_what_they_read, relation_expressions, source_order};

/// What an output is that the IR gives no type or a wrong one: always None, or a value of this type.
type Held = Option<Arc<TypeRefIR>>;

/// These outputs, by their relations and names.
#[derive(Debug, Default)]
pub struct Nulls(HashMap<Arc<SymbolId>, HashMap<String, Held>>);

impl Nulls {
    /// Those of `relations`, whose values read None itself from now on.
    pub fn read_in(relations: &mut Relations) -> Self {
        let mut nulls = Self::default();
        let every = relations.keys().cloned().collect();
        // A cycle is refused where a statement is written.
        let ordered = after_what_they_read(every, HashSet::new(), relations).unwrap_or_default();
        for item in ordered {
            if let Some(relation) = relations.get_mut(&item.symbol) {
                while nulls.read(relation) {}
            }
        }
        nulls
    }

    /// The values of `relation` read None itself from now on; whether an output is known only now.
    pub fn read(&mut self, relation: &mut Arc<RelationIR>) -> bool {
        // Only a QUALIFY reads the outputs by their names alone. Elsewhere a column of a source
        // without a shape looks so.
        let own = Some(&*relation.symbol);
        let reads = |parts: Vec<ExpressionIR>, own| {
            source_order(parts)
                .any(|part| part.is_null_literal() || self.held(&part, own).is_some())
        };
        let qualify = relation.qualify.iter().map(|item| item.expression.clone());
        if !reads(relation_expressions(relation), None) && !reads(qualify.collect(), own) {
            return false;
        }
        let mut mapped = (**relation).clone();
        let qualify = mapped.qualify.take();
        mapped = map_expressions(&mapped, &mut |item| Some(self.value(item, None, false)));
        mapped.qualify = qualify.map(|mut item| {
            let test = &mut Arc::make_mut(&mut item).expression;
            *test = self.value(test, own, false);
            item
        });
        let mut found = Vec::new();
        for (before, after) in relation.projections.iter().zip(&mapped.projections) {
            let Some(name) = &after.name else { continue };
            if self.is_none(&after.expression, None) {
                found.push((name.clone(), None));
            } else if kind(&before.expression) != kind(&after.expression) {
                found.push((name.clone(), Some(after.expression.value_type().clone())));
            }
        }
        *relation = Arc::new(mapped);
        if found.is_empty() {
            return false;
        }
        let known = self.0.entry(relation.symbol.clone()).or_default();
        let count = known.len();
        known.extend(found);
        known.len() > count
    }

    /// What a column is known to be. One without an owner is an output of `own`.
    fn held(&self, expression: &ExpressionIR, own: Option<&SymbolId>) -> Option<&Held> {
        let (owner, name) = column(expression)?;
        self.0.get(owner.or(own)?)?.get(name)
    }

    /// Whether an expression without a type is None in each row.
    fn is_none(&self, expression: &ExpressionIR, own: Option<&SymbolId>) -> bool {
        let is_none = |part: &ExpressionIR| self.is_none(part, own);
        if expression.is_null_literal() {
            return true;
        }
        if let Some(held) = self.held(expression, own) {
            return held.is_none();
        }
        if is_typed(expression) {
            return false;
        }
        match expression {
            ExpressionIR::ConditionalIR(node) => {
                is_none(&node.when_true) && is_none(&node.when_false)
            }
            ExpressionIR::UnaryIR(node) => is_none(&node.operand),
            ExpressionIR::BinaryIR(node) => match &*node.operator {
                "and" | "or" => is_none(&node.left) && is_none(&node.right),
                _ => is_none(&node.left) || is_none(&node.right),
            },
            ExpressionIR::CallIR(call) => match &*call.callee {
                "coalesce" => call.arguments.iter().all(is_none),
                "abs" | "nullif" => call.arguments.first().is_some_and(is_none),
                _ => false,
            },
            _ => false,
        }
    }

    /// `item` with NULL for each part that is None and stands `beside` another value or in one. An
    /// output, a key or an operand of a test keeps its form: its type is nobody's.
    fn value(&self, item: &ExpressionIR, own: Option<&SymbolId>, beside: bool) -> ExpressionIR {
        if self.is_none(item, own) {
            // MySQL knows a CASE, COALESCE or NULLIF of NULLs as one.
            return if beside && !is_untyped_null(item) {
                ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                    span: item.span().clone(),
                    value_type: item.value_type().clone(),
                    value: StaticValue::None,
                }))
            } else {
                item.clone()
            };
        }
        let values = matches!(
            item,
            ExpressionIR::ConditionalIR(_)
                | ExpressionIR::CallIR(_)
                | ExpressionIR::UnaryIR(_)
                | ExpressionIR::BinaryIR(_)
                | ExpressionIR::BetweenIR(_)
        );
        let mut whole = true;
        let value = item.rewrite(&mut |part| {
            (!std::mem::take(&mut whole)).then(|| self.value(part, own, values))
        });
        if let ExpressionIR::BetweenIR(range) = &value {
            return bounded(range).unwrap_or(value);
        }
        let held = self.held(&value, own).cloned().flatten();
        match held.or_else(|| timestamp(&value)) {
            Some(value_type) => typed(value, value_type),
            None if is_typed(&value) => value,
            None => typed_by_parts(value),
        }
    }
}

fn is_typed(expression: &ExpressionIR) -> bool {
    expression.value_type().canonical_kind != TypeKindIR::Unknown
}

fn kind(expression: &ExpressionIR) -> (TypeKindIR, &str) {
    let value_type = expression.value_type();
    (value_type.canonical_kind, &value_type.canonical_name)
}

/// The type of an `expression` that the analysis takes for a Date, where a part that gives it its
/// type is a Timestamp.
fn timestamp(expression: &ExpressionIR) -> Held {
    let parts: Vec<_> = match expression {
        ExpressionIR::ConditionalIR(node) => vec![&node.when_true, &node.when_false],
        ExpressionIR::CallIR(call) => match &*call.callee {
            "add_months" | "nullif" => call.arguments.iter().take(1).collect(),
            "coalesce" | "date_trunc" => call.arguments.iter().collect(),
            _ => Vec::new(),
        },
        ExpressionIR::AggregateCallIR(call) => call.arguments.iter().collect(),
        ExpressionIR::WindowCallIR(call) => call.arguments.iter().collect(),
        ExpressionIR::AggregateWindowCallIR(call) => call.arguments.iter().collect(),
        _ => Vec::new(),
    };
    let found = parts.into_iter().find(|part| is_builtin(part, "Timestamp"));
    found
        .filter(|_| is_builtin(expression, "Date"))
        .map(|part| part.value_type().clone())
}

/// A range with a bound that is None as the test of its other bound and None. MySQL compares the
/// three values of a BETWEEN as one type, and NULL makes that a binary64.
fn bounded(range: &BetweenIR) -> Option<ExpressionIR> {
    let (operator, bound, none) = if is_untyped_null(&range.upper) {
        (">=", &range.lower, &range.upper)
    } else if is_untyped_null(&range.lower) {
        ("<=", &range.upper, &range.lower)
    } else {
        return None;
    };
    let test = ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
        span: range.span.clone(),
        value_type: range.value_type.clone(),
        left: range.value.clone(),
        operator: operator.to_owned(),
        right: bound.clone(),
    }));
    Some(ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: range.span.clone(),
        value_type: range.value_type.clone(),
        left: test,
        operator: "and".to_owned(),
        right: none.clone(),
    })))
}

/// `expression`, which has no type, with the one that the analysis gives it where it knows its
/// parts. Those that are None add nothing to it.
fn typed_by_parts(expression: ExpressionIR) -> ExpressionIR {
    if let ExpressionIR::CastIR(cast) = &expression {
        let to_decimal = cast.target.canonical_name == "Decimal";
        let from = decimals::operand(&cast.value).filter(|_| to_decimal);
        let digits = cast.target.digits.0;
        let rounds = from.is_some_and(|from| decimal_types::converted(from, digits).is_err());
        if rounds || !is_typed(&cast.value) {
            // The SQL refuses a conversion without a type.
            return expression;
        }
        let target = nullable(&cast.target, digits.or(from));
        return typed(expression, target);
    }
    let Some(value_type) = type_of_parts(&expression) else {
        return expression;
    };
    if value_type.canonical_name != "Decimal" {
        return typed(expression, nullable(&value_type, None));
    }
    // An Int literal beside a Decimal has the digits that it writes.
    let expression = expression.map_expression_fields(|part| match _signed_int_literal(part) {
        Some(value) => {
            let mut written = (**part.value_type()).clone();
            written.digits.0 = Some(decimal_types::int_literal(&value.to_string()));
            typed(part.clone(), Arc::new(written))
        }
        None => part.clone(),
    });
    let digits = digits_of_parts(&expression);
    typed(expression, nullable(&value_type, digits))
}

/// The parts of an expression that give it its value, but for those that are None.
fn parts(expression: &ExpressionIR) -> Vec<&ExpressionIR> {
    let mut parts = match expression {
        ExpressionIR::ConditionalIR(node) => vec![&node.when_true, &node.when_false],
        ExpressionIR::UnaryIR(node) => vec![&node.operand],
        ExpressionIR::BinaryIR(node) => vec![&node.left, &node.right],
        ExpressionIR::CallIR(call) if matches!(&*call.callee, "coalesce" | "nullif" | "abs") => {
            call.arguments.iter().collect()
        }
        _ => Vec::new(),
    };
    parts.retain(|part| !is_untyped_null(part));
    parts
}

fn type_of_parts(expression: &ExpressionIR) -> Held {
    let parts = parts(expression);
    let first = *parts.first()?;
    let is = |name| parts.iter().find(|part| is_builtin(part, name)).copied();
    let all = |known: &dyn Fn(&ExpressionIR) -> bool| parts.iter().all(|part| known(part));
    let one = if all(&|part| kind(part) == kind(first)) {
        first
    } else if let Some(float) = is("Float") {
        // A number that is written beside a Float is one.
        let number = |part: &ExpressionIR| number_literal(part).is_some();
        all(&|part| number(part) || is_builtin(part, "Float") || is_builtin(part, "Int"))
            .then_some(float)?
    } else if let Some(decimal) = is("Decimal") {
        all(&|part| is_builtin(part, "Decimal") || is_builtin(part, "Int")).then_some(decimal)?
    } else if matches!(expression, ExpressionIR::CallIR(call) if call.callee == "nullif") {
        first // A text beside an enum or a time spells one.
    } else {
        // A Date beside a Timestamp is one, at midnight.
        let time = |part: &ExpressionIR| is_builtin(part, "Date") || is_builtin(part, "Timestamp");
        is("Timestamp").filter(|_| all(&time))?
    };
    let computes = matches!(expression, ExpressionIR::BinaryIR(_))
        && !["Int", "Bool", "Decimal", "Float"]
            .iter()
            .any(|name| is_builtin(one, name));
    (is_typed(one) && !computes).then(|| one.value_type().clone())
}

/// The digits of a Decimal from those of its parts; None where a part has none.
fn digits_of_parts(expression: &ExpressionIR) -> Option<DecimalType> {
    let digits = parts(expression)
        .into_iter()
        .map(decimals::operand)
        .collect::<Option<Vec<_>>>()?;
    match (expression, &*digits) {
        (ExpressionIR::BinaryIR(node), &[left, right]) => {
            match decimal_quotients::arithmetic(&node.operator, left, right)? {
                Ok(computed) => Some(computed.digits),
                // More places than any value has, which MySQL's limit then refuses.
                Err(fine) => Some(DecimalType {
                    precision: fine.scale,
                    scale: fine.scale,
                }),
            }
        }
        _ => Some(decimal_types::branches(&digits).digits),
    }
}

/// `value_type` with these digits for a value that can be None.
fn nullable(value_type: &TypeRefIR, digits: Option<DecimalType>) -> Arc<TypeRefIR> {
    Arc::new(TypeRefIR {
        nullability: NullabilityIR::Nullable,
        digits: Digits(digits, false),
        ..value_type.clone()
    })
}

/// `expression` with this type.
pub(crate) fn typed(mut expression: ExpressionIR, value_type: Arc<TypeRefIR>) -> ExpressionIR {
    match &mut expression {
        ExpressionIR::AggregateCallIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::WindowCallIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::AggregateWindowCallIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::FieldRefIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::AnyFieldIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::ConditionalIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::UnaryIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::BinaryIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::CallIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::CastIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::LiteralIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::ComparisonIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::MembershipIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::BetweenIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::IsNullIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::ExistsIR(node) => Arc::make_mut(node).value_type = value_type,
        ExpressionIR::ExpressionIRBase(node) => Arc::make_mut(node).value_type = value_type,
    }
    expression
}
