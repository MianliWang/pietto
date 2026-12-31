//! Build a SQLite statement from checked projections, joins and grouped values.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// A value `_expected_ast` builds: an expression, an aggregate, a group key, or what a key
/// or a grouped output ends at.
enum Built<'p> {
    Expression(&'p ProjectSQLExpression),
    Aggregate(Arc<ProjectSQLAggregate>),
    Key(Arc<ProjectSQLGroupKey>),
    Other,
}

fn built(end: Option<End>) -> Built<'static> {
    match end {
        Some(End::Aggregate(aggregate)) => Built::Aggregate(aggregate),
        Some(End::Key(key)) => Built::Key(key),
        _ => Built::Other,
    }
}

/// The column that `value` reads as its file holds it, for a use that no order and no units
/// matter to: one `Decimal` has one stored value.
fn stored(value: SQLiteExpression) -> SQLiteExpression {
    match value {
        SQLiteExpression::SQLiteColumn(column) => {
            SQLiteExpression::SQLiteColumn(stored_column(&column))
        }
        value => value,
    }
}

fn stored_column(column: &SQLiteColumn) -> Arc<SQLiteColumn> {
    Arc::new(SQLiteColumn {
        units: None,
        epoch: false,
        ..column.clone()
    })
}

/// The average `value` with its totals behind it, for the `round` of a later SELECT.
fn handed(value: SQLiteExpression) -> SQLiteExpression {
    match value {
        SQLiteExpression::SQLiteDecimal(mean) => {
            SQLiteExpression::SQLiteDecimal(Arc::new(SQLiteDecimal {
                recipe: Recipe::Handed(Box::new(mean.recipe.clone())),
                ..(*mean).clone()
            }))
        }
        SQLiteExpression::SQLiteColumn(column) => {
            SQLiteExpression::SQLiteColumn(Arc::new(SQLiteColumn {
                average: None,
                ..(*column).clone()
            }))
        }
        value => value,
    }
}

/// Reads two columns of one storage and scale that are tested for equality as their files hold
/// them, so that an index serves.
fn as_stored(sides: &mut [SQLiteExpression]) {
    if let [
        SQLiteExpression::SQLiteColumn(left),
        SQLiteExpression::SQLiteColumn(right),
    ] = sides
        && (left.units, left.epoch) == (right.units, right.epoch)
    {
        (*left, *right) = (stored_column(left), stored_column(right));
    }
}

/// `operands` in the SQL of `recipe`, one node of the plan or, where not `counted`, none.
fn recipe(recipe: Recipe, operands: Vec<SQLiteExpression>, counted: bool) -> SQLiteExpression {
    SQLiteExpression::SQLiteDecimal(Arc::new(SQLiteDecimal {
        subject: operands.first().map_or(0, SQLiteExpression::subject),
        recipe,
        operands,
        counted,
    }))
}

/// A number literal as the text of a pair.
fn constant(text: String, subject: Subject) -> SQLiteExpression {
    SQLiteExpression::SQLiteDecimal(Arc::new(SQLiteDecimal {
        recipe: Recipe::Constant(text),
        operands: Vec::new(),
        counted: true,
        subject,
    }))
}

/// The nested builders of `_expected_ast`: parameters are numbered by first read in
/// rendering order, which is the order the AST is built in.
struct Builder<'v, 'a> {
    view: &'v _View<'a>,
    subjects: &'v mut Subjects,
    numbers: &'v mut IndexMap<i64, i64>,
    float_picks: BTreeSet<Subject>,
}

impl Builder<'_, '_> {
    fn number(&mut self, r#ref: &Arc<Ref>) -> Subject {
        number(self.subjects, r#ref)
    }

    fn parameter(&mut self, parameter: i64, subject: &Arc<Ref>) -> Arc<SQLiteParameter> {
        let next = self.numbers.len() as i64 + 1;
        Arc::new(SQLiteParameter {
            number: *self.numbers.entry(parameter).or_insert(next),
            parameter,
            subject: self.number(subject),
        })
    }

    fn count(&mut self, count: Count<i64>, subject: &Arc<Ref>) -> Count {
        match count {
            Count::Static(value) => Count::Static(value),
            Count::Parameter(ordinal) => Count::Parameter(self.parameter(ordinal, subject)),
        }
    }

    /// An aggregate, or only the calls that the recipe around it reads as its `parts`.
    fn aggregate(
        &mut self,
        found: &ProjectSQLAggregate,
        subject: &Arc<Ref>,
        parts: bool,
    ) -> Got<SQLiteExpression> {
        let function = _function(self.view.ast, found).unwrap_or_else(|| "None".to_owned());
        if grouping::is_flag(&function) {
            let keys = grouping::flag_places(self.view.ast, self.view.whole, found);
            return Ok(SQLiteExpression::SQLiteFlag(Arc::new(SQLiteFlag {
                keys: keys.ok_or(Missing)?,
                subject: self.number(subject),
            })));
        }
        ensure(has(FUNCTIONS, &function))?;
        let count = matches!(function.as_str(), "count" | "count_distinct");
        let mut arguments = found.arguments.iter().map(|argument| -> Got<_> {
            let value = self.value(Built::Expression(self.view.expression(argument)))?;
            Ok(if count { stored(value) } else { value })
        });
        let argument = arguments.next().transpose()?;
        let second_argument = arguments.next().transpose()?;
        let remaining_arguments = arguments.collect::<Got<Vec<_>>>()?;
        let authored = &self
            .view
            .ast
            .get(aggregate_call(self.view.ast, &found.source))
            .aggregate_order_by;
        ensure(authored.len() == found.order_by.len())?;
        let mut order_by = Vec::new();
        for (item, expression) in authored.iter().zip(&found.order_by) {
            let descending = match self.view.ast.get(*item).direction.as_deref() {
                None | Some("asc") => false,
                Some("desc") => true,
                _ => return Err(Missing),
            };
            let value = self.value(Built::Expression(self.view.expression(expression)))?;
            let owner = self.number(expression);
            let nulls_first = self.view.ast.get(*item).null_order().is_first();
            order_by.push(self.key(value, Some((descending, nulls_first)), owner)?);
        }
        let collate = matches!(function.as_str(), "count_distinct" | "min" | "max")
            && self.text(argument.as_ref())?;
        let subject = self.number(subject);
        let first = found.arguments.first().map(|a| self.view.expression(a));
        self.extreme(&function, first.and_then(_tag).as_deref(), subject);
        let found_recipe = self.view.proofs.recipes.get(&found.r#ref);
        let or_zero = function == "sum" && !parts && sum_or_zero(self.view.whole, found);
        let aggregate = SQLiteExpression::SQLiteAggregate(Arc::new(SQLiteAggregate {
            function: match found_recipe.and_then(Recipe::parts) {
                Some(parts) => parts.to_owned(),
                None => accumulator(
                    function,
                    first.and_then(_tag).as_deref(),
                    self.view.proofs.unproved.contains(&found.r#ref),
                ),
            },
            argument,
            second_argument,
            remaining_arguments,
            order_by,
            collate,
            or_zero,
            subject,
        }));
        Ok(match found_recipe.filter(|_| !parts) {
            Some(found) => recipe(found.clone(), vec![aggregate], false),
            None => aggregate,
        })
    }

    fn value(&mut self, node: Built<'_>) -> Got<SQLiteExpression> {
        let Built::Expression(expression) = node else {
            return self.own(node);
        };
        if matches!(expression, E::ProjectSQLRelationMembership(_)) {
            return self.own(node); // whose scaling is that of its relation's column
        }
        let scaling = self.view.proofs.scaled.get(expression.r#ref()).copied();
        if let Some(Scaling {
            lift: Some((from, to)),
            rounding,
            ..
        }) = scaling
        {
            if let (To::Pair(scale), Some((literal, negated))) =
                (to, signed_literal(self.view, expression))
            {
                let value = literal_value(self.view.ast, literal).ok_or(Missing)?;
                return self.constant(&value, negated, scale, rounding.is_some(), expression);
            }
            let value = self.own(node)?;
            return Ok(recipe(Recipe::Lift(from, to), vec![value], false));
        }
        if let (None, Some(value @ LiteralValue::Decimal(_))) =
            (scaling, literal_value(self.view.ast, expression))
            && let Held::Pair(scale) = literal_held(&value)
        {
            return self.constant(&value, false, scale, false, expression);
        }
        let value = self.own(node)?;
        let (value, power, limit) = match (&value, scaling) {
            (SQLiteExpression::SQLiteLiteral(n), _)
                if scaling.is_some() || matches!(n.value, LiteralValue::Decimal(_)) =>
            {
                let own = i64::from(literal_held(&n.value).scale());
                let scale = scaling.map_or(own, |scaling| scaling.scale);
                let rounding = scaling.and_then(|scaling| scaling.rounding);
                let rounding = rounding.unwrap_or(Rounding::Down);
                let value = literal_units(&n.value, scale, rounding).ok_or(Missing)?;
                let subject = n.subject;
                let units =
                    SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral { value, subject }));
                (units, 0, scaling.and_then(|scaling| scaling.limit))
            }
            (_, Some(scaling)) => (value, scaling.power, scaling.limit),
            (_, None) => return Ok(value),
        };
        if power == 0 && limit.is_none() {
            return Ok(value);
        }
        Ok(SQLiteExpression::SQLiteScaled(Arc::new(SQLiteScaled {
            subject: value.subject(),
            operand: value,
            power: u32::try_from(power).map_err(|_| Missing)?,
            limit,
        })))
    }

    /// The set operation of the SELECT, with the columns of `exports`.
    fn set(&mut self, body: &Arc<ProjectSQLSetBody>, exports: &[usize]) -> Got<SQLiteSet> {
        let view = self.view;
        let subject = self.number(&body.r#ref);
        let all = body.quantifier == SetOperationQuantifier::All;
        let recursive = body.kind == SetOperationKind::RecursiveUnion;
        if recursive
            && (all
                || pietto_ast::syntax_admission::recursive_width(exports.len()).is_none()
                || body.operands.len() != 2)
        {
            return Err(Missing);
        }
        let compares = body.kind != SetOperationKind::Union || !all;
        let mut operands: Vec<_> = (body.operands.iter())
            .map(|operand| SQLiteOperand {
                values: Vec::new(),
                subject: self.number(operand),
            })
            .collect();
        let mut columns = Vec::new();
        for (position, fields) in exports.iter().zip(view.set_columns()?) {
            let tag = view
                .plan
                .exports
                .get(*position)
                .and_then(|export| _type_name(export));
            if recursive
                && (!matches!(tag.as_deref(), Some("Int" | "Text"))
                    || columns.len() == 2 * (exports.len() / 2) && tag.as_deref() != Some("Int"))
            {
                return Err(Missing);
            }
            columns.push(SQLiteSetColumn {
                position: *position,
                collate: compares && binary_collation(tag.as_deref()),
                zero: compares && tag.as_deref() == Some("Float"),
            });
            for ((field, stands), operand) in fields.into_iter().zip(&mut operands) {
                let column = view.column(field, operand.subject);
                let value = SQLiteExpression::SQLiteColumn(column);
                operand.values.push(match stands {
                    Some(SetValue::Null) => {
                        SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                            value: LiteralValue::None,
                            subject: operand.subject,
                        }))
                    }
                    Some(SetValue::Pair(lift)) => recipe(lift, vec![value], false),
                    Some(SetValue::Units(power)) => {
                        SQLiteExpression::SQLiteScaled(Arc::new(SQLiteScaled {
                            subject: value.subject(),
                            operand: value,
                            power,
                            limit: None,
                        }))
                    }
                    None => value,
                });
            }
        }
        if columns.is_empty() {
            // Only the rows are read.
            columns.push(SQLiteSetColumn {
                position: 0,
                collate: false,
                zero: false,
            });
            for operand in &mut operands {
                let one = SQLiteLiteral {
                    value: LiteralValue::Int(PyInt::from(1)),
                    subject: operand.subject,
                };
                (operand.values).push(SQLiteExpression::SQLiteLiteral(Arc::new(one)));
            }
        }
        Ok(SQLiteSet {
            operation: body.kind,
            all,
            columns,
            operands,
            subject,
        })
    }

    /// The literal `value` as a pair.
    fn constant(
        &mut self,
        value: &LiteralValue,
        negated: bool,
        scale: u32,
        compared: bool,
        node: &ProjectSQLExpression,
    ) -> Got<SQLiteExpression> {
        let text = pair_constant(value, negated, scale, compared).ok_or(Missing)?;
        Ok(constant(text, self.number(node.r#ref())))
    }

    /// `node`, an exact number as it stands at its own decimal places.
    fn own(&mut self, node: Built<'_>) -> Got<SQLiteExpression> {
        let view = self.view;
        let node = match node {
            Built::Aggregate(found) => return self.aggregate(&found, &found.r#ref, false),
            Built::Key(key) => {
                let field = view.field(&key.input).ok_or(Missing)?;
                let subject = self.number(&key.r#ref);
                return Ok(SQLiteExpression::SQLiteColumn(view.column(field, subject)));
            }
            Built::Other => return Err(Missing),
            Built::Expression(node) => node,
        };
        let subject = node.r#ref();
        match node {
            // A `having` read of a selected key or aggregate, written as that key or
            // aggregate, never as its output alias.
            E::ProjectSQLResultReference(e) if view.direct(node).is_none() => {
                match view.end(&e.port) {
                    Some(End::Aggregate(found)) => return self.aggregate(&found, subject, false),
                    // In a grouping set this read is the key, even below
                    // a guard. The renderer identifies omitted keys by subject.
                    Some(End::Key(found)) if !grouping::sets_of(view.plan).is_empty() => {
                        return self.own(Built::Key(found));
                    }
                    Some(End::Key(found)) => {
                        let field = view.field(&found.input).ok_or(Missing)?;
                        let subject = self.number(subject);
                        return Ok(SQLiteExpression::SQLiteColumn(view.column(field, subject)));
                    }
                    _ => return Err(Missing),
                }
            }
            E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLMatchReference(_)
            | E::ProjectSQLResultReference(_)
            | E::ProjectSQLWindowReference(_)
            | E::ProjectSQLAnyReference(_) => {
                let field = view.direct(node).ok_or(Missing)?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteColumn(view.column(field, subject)));
            }
            E::ProjectSQLAny(e) => {
                let alias = *view.uses.get(&e.r#use).ok_or(Missing)?;
                let predicate = self.value(Built::Expression(view.expression(&e.predicate)))?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteExists(Arc::new(SQLiteExists {
                    input: alias as i64,
                    predicate: Some(predicate),
                    subject,
                })));
            }
            E::ProjectSQLRelationExists(e) => {
                let alias = *view.uses.get(&e.r#use).ok_or(Missing)?;
                return Ok(SQLiteExpression::SQLiteExists(Arc::new(SQLiteExists {
                    input: alias as i64,
                    predicate: None,
                    subject: self.number(subject),
                })));
            }
            E::ProjectSQLRelationMembership(e) => {
                let field = view.nested_field(node).ok_or(Missing)?;
                let tag = _type_name(&view.ports[field]);
                let value = self.compared(view.expression(&e.value), tag.as_deref())?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteRelationMembership(Arc::new(
                    SQLiteRelationMembership {
                        value,
                        column: view.column(field, subject),
                        power: (view.proofs.scaled.get(node.r#ref()))
                            .map_or(0, |scaling| scaling.power as u32),
                        lift: (view.proofs.scaled.get(node.r#ref()))
                            .and_then(|scaling| scaling.lift),
                        negated: view.ast.get(e.expression).negated,
                        collate: binary_collation(tag.as_deref()),
                        real: tag.as_deref() == Some("Float"),
                        subject,
                    },
                )));
            }
            E::ProjectSQLRelationScalar(_) => {
                let field = view.nested_field(node).ok_or(Missing)?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteRelationScalar(Arc::new(
                    SQLiteRelationScalar {
                        column: view.column(field, subject),
                        subject,
                    },
                )));
            }
            E::ProjectSQLLiteral(_) => {
                let value = literal_value(view.ast, node).ok_or(Missing)?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                    value,
                    subject,
                })));
            }
            E::ProjectSQLParameterRead(e) => {
                let node = self.parameter(e.parameter.ordinal, subject);
                return Ok(SQLiteExpression::SQLiteParameter(node));
            }
            _ => {}
        }
        let children = view.children(node);
        if let Some(found) = view.proofs.recipes.get(subject) {
            let mut operands = Vec::new();
            for (at, child) in children.into_iter().enumerate() {
                // The sum and the count of an average are parts of the same recipe.
                let average = (matches!(found, Recipe::Mean { .. }) && at == 0)
                    .then(|| view.end(child.port()?))
                    .flatten();
                operands.push(match average {
                    Some(End::Aggregate(found)) => self.aggregate(&found, child.r#ref(), true)?,
                    _ => self.value(Built::Expression(child))?,
                });
            }
            return Ok(SQLiteExpression::SQLiteDecimal(Arc::new(SQLiteDecimal {
                recipe: found.clone(),
                operands,
                counted: true,
                subject: self.number(subject),
            })));
        }
        if let Some((function, text)) = view.scalar(node) {
            if function == IN_UTC {
                let [time] = children.as_slice() else {
                    return Err(Missing);
                };
                let Some((LiteralValue::Str(text), _)) = view.fixed(time.r#ref()) else {
                    return self.value(Built::Expression(time));
                };
                let value = spelled("Timestamp", text).ok_or(Missing)?;
                let subject = self.number(time.r#ref());
                let literal = SQLiteLiteral { value, subject };
                return Ok(SQLiteExpression::SQLiteLiteral(Arc::new(literal)));
            }
            let same = function == "same_value";
            let tag = view.compared(&children).filter(|_| same);
            let mut arguments = (children.into_iter())
                .map(|arg| self.compared(arg, tag.as_deref()))
                .collect::<Got<Vec<_>>>()?;
            if let Some(bin) = view.proofs.bins.get(subject) {
                for number in [bin.width, bin.before] {
                    let subject = self.number(subject);
                    let value = LiteralValue::Int(PyInt::from(number));
                    let number = SQLiteLiteral { value, subject };
                    arguments.push(SQLiteExpression::SQLiteLiteral(Arc::new(number)));
                }
            }
            if same {
                as_stored(&mut arguments);
            }
            count_on(function, &mut arguments);
            return Ok(SQLiteExpression::SQLiteScalar(Arc::new(SQLiteScalar {
                function: function.to_owned(),
                arguments,
                text,
                subject: self.number(subject),
            })));
        }
        let operator = view.arithmetic(node);
        if let Some(operator) = operator {
            if ARITHMETIC.contains(&operator.as_str()) && children.len() == 2 {
                let left = self.value(Built::Expression(children[0]))?;
                let right = self.value(Built::Expression(children[1]))?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteArithmetic(Arc::new(
                    SQLiteArithmetic {
                        operator,
                        left,
                        right,
                        subject,
                    },
                )));
            }
            let [operand] = children.as_slice() else {
                return Err(Missing);
            };
            let operand = self.value(Built::Expression(operand))?;
            let subject = self.number(subject);
            return Ok(if operator == "abs" {
                SQLiteExpression::SQLiteAbs(Arc::new(SQLiteAbs { operand, subject }))
            } else {
                SQLiteExpression::SQLiteNegative(Arc::new(SQLiteNegative { operand, subject }))
            });
        }
        match node {
            E::ProjectSQLComparison(e) => {
                let [left, right] = children.as_slice() else {
                    return Err(Missing);
                };
                let operator = lookup(OPERATORS, &view.ast.get(e.expression).operator)
                    .ok_or(Missing)?
                    .to_owned();
                let tag = view.compared(&children);
                let collate = binary_collation(tag.as_deref());
                let mut sides = [
                    self.compared(left, tag.as_deref())?,
                    self.compared(right, tag.as_deref())?,
                ];
                if matches!(operator.as_str(), "=" | "<>") {
                    as_stored(&mut sides);
                }
                let [left, right] = sides;
                let subject = self.number(subject);
                Ok(SQLiteExpression::SQLiteComparison(Arc::new(
                    SQLiteComparison {
                        operator,
                        left,
                        right,
                        collate,
                        subject,
                    },
                )))
            }
            E::ProjectSQLBetween(_) if view.two_tests(node) => {
                let [value, lower, upper] = children.as_slice() else {
                    return Err(Missing);
                };
                let mut test = |operator: &str, bound: &ProjectSQLExpression| {
                    let tag = view.compared(&[value, bound]);
                    Ok(SQLiteExpression::SQLiteComparison(Arc::new(
                        SQLiteComparison {
                            operator: operator.to_owned(),
                            left: self.compared(value, tag.as_deref())?,
                            right: self.compared(bound, tag.as_deref())?,
                            collate: false,
                            subject: self.number(subject),
                        },
                    )))
                };
                let (left, right) = (test(">=", lower)?, test("<=", upper)?);
                Ok(SQLiteExpression::SQLiteLogical(Arc::new(SQLiteLogical {
                    operator: "AND".to_owned(),
                    left,
                    right,
                    subject: self.number(subject),
                })))
            }
            E::ProjectSQLBetween(_) => {
                let [value, lower, upper] = children.as_slice() else {
                    return Err(Missing);
                };
                let tag = view.tested(&children);
                Ok(SQLiteExpression::SQLiteBetween(Arc::new(SQLiteBetween {
                    collate: binary_collation(tag.as_deref()),
                    value: self.compared(value, tag.as_deref())?,
                    lower: self.compared(lower, tag.as_deref())?,
                    upper: self.compared(upper, tag.as_deref())?,
                    subject: self.number(subject),
                })))
            }
            E::ProjectSQLMembership(e) => {
                let tag = view.tested(&children);
                let (value, options) = children.split_first().ok_or(Missing)?;
                Ok(SQLiteExpression::SQLiteMembership(Arc::new(
                    SQLiteMembership {
                        collate: binary_collation(tag.as_deref()),
                        value: self.compared(value, tag.as_deref())?,
                        options: options
                            .iter()
                            .map(|option| self.compared(option, tag.as_deref()))
                            .collect::<Got<_>>()?,
                        negated: view.ast.get(e.expression).negated,
                        subject: self.number(subject),
                    },
                )))
            }
            E::ProjectSQLBinary(e) => {
                let [left, right] = children.as_slice() else {
                    return Err(Missing);
                };
                let operator = lookup(LOGICAL, &view.ast.get(e.expression).operator)
                    .ok_or(Missing)?
                    .to_owned();
                let left = self.value(Built::Expression(left))?;
                let right = self.value(Built::Expression(right))?;
                let subject = self.number(subject);
                Ok(SQLiteExpression::SQLiteLogical(Arc::new(SQLiteLogical {
                    operator,
                    left,
                    right,
                    subject,
                })))
            }
            E::ProjectSQLUnary(_) | E::ProjectSQLIsNull(_) => {
                let [operand] = children.as_slice() else {
                    return Err(Missing);
                };
                let operand = self.value(Built::Expression(operand))?;
                let subject = self.number(subject);
                Ok(match node {
                    E::ProjectSQLIsNull(e) => {
                        let negated = view.ast.get(e.expression).negated;
                        SQLiteExpression::SQLiteIsNull(Arc::new(SQLiteIsNull {
                            operand: stored(operand),
                            negated,
                            subject,
                        }))
                    }
                    _ => SQLiteExpression::SQLiteNot(Arc::new(SQLiteNot { operand, subject })),
                })
            }
            _ => Err(Missing),
        }
    }

    /// `node`, where a `Text` literal beside a `Date`, `Timestamp` or `UUID` (`tag`) is the value it
    /// spells, which renders as the stored values are, a `Date` beside a `Timestamp` its
    /// first instant, and an `Int` beside a `Float` `Float(value)`: SQLite compares the two exactly,
    /// which no other target does.
    fn compared(
        &mut self,
        node: &ProjectSQLExpression,
        tag: Option<&str>,
    ) -> Got<SQLiteExpression> {
        let text = match literal_of(self.view.ast, node) {
            Some(LiteralValue::Str(text)) => Some(text),
            _ => None,
        };
        if let (Some("UUID"), Some(text)) = (tag, text) {
            let value = constants::uuid(text).ok_or(Missing)?;
            let subject = self.number(node.r#ref());
            return Ok(SQLiteExpression::SQLiteUuid(Arc::new(SQLiteUuid {
                value,
                subject,
            })));
        }
        if let (Some(tag @ ("Date" | "Timestamp")), Some(text)) = (tag, text) {
            let value = spelled(tag, text).ok_or(Missing)?;
            let subject = self.number(node.r#ref());
            return Ok(SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                value,
                subject,
            })));
        }
        let value = self.value(Built::Expression(node))?;
        let Some(function) = conversion(self.view.ast, node, tag) else {
            return Ok(value);
        };
        Ok(SQLiteExpression::SQLiteScalar(Arc::new(SQLiteScalar {
            function: function.to_owned(),
            arguments: vec![value],
            text: function == "timestamp_of",
            subject: self.number(node.r#ref()),
        })))
    }

    fn text(&self, column: Option<&SQLiteExpression>) -> Got<bool> {
        let column = match column {
            Some(SQLiteExpression::SQLiteColumn(column)) => column,
            Some(SQLiteExpression::SQLiteScalar(n)) => {
                return Ok(n.text && n.function != "same_value");
            }
            // A civil MIN or MAX keeps its argument's text, which it collates.
            Some(SQLiteExpression::SQLiteAggregate(agg)) => {
                return Ok(agg.function == "string_agg"
                    || (matches!(agg.function.as_str(), "min" | "max") && agg.collate));
            }
            _ => return Ok(false),
        };
        let position = *self
            .view
            .columns
            .get(&(column.input, column.field))
            .ok_or(Missing)?;
        Ok(binary_collation(
            _type_name(&self.view.ports[position]).as_deref(),
        ))
    }

    fn key(
        &mut self,
        column: SQLiteExpression,
        order: Option<(bool, bool)>,
        subject: Subject,
    ) -> Got<Arc<SQLiteKey>> {
        let collate = self.text(Some(&column))?;
        let field = match &column {
            SQLiteExpression::SQLiteColumn(column) => {
                self.view.columns.get(&(column.input, column.field))
            }
            _ => None,
        };
        let nullable = field.is_none_or(|field| {
            self.view.ports[*field].field.effective_nullability
                != ProjectRowFieldNullability::NonNull
        });
        Ok(Arc::new(SQLiteKey {
            value: if order.is_none() {
                stored(column)
            } else {
                column
            },
            collate,
            descending: order.map(|(descending, _)| descending),
            nulls_first: order.is_some_and(|(_, nulls_first)| nulls_first),
            nullable,
            subject,
        }))
    }

    fn window_key(&mut self, key: &WindowKey, subject: Subject) -> Got<SQLiteExpression> {
        match key {
            WindowKey::Field(field) => Ok(SQLiteExpression::SQLiteColumn(
                self.view.column(*field, subject),
            )),
            WindowKey::Expression(r) => self.value(Built::Expression(self.view.expression(r))),
        }
    }
    fn window(&mut self, found: &ProjectSQLWindow) -> Got<SQLiteExpression> {
        let view = self.view;
        let admitted = view.window(found)?.ok_or(Missing)?;
        let read = admitted.argument.as_ref();
        let tag = read.and_then(|(_, field)| _type_name(&view.ports[*field]));
        let held = read.and_then(|(_, field)| view.digits(*field).map(|_| view.held(*field)));
        // The placeholders are numbered in rendering order: the arguments, then the frame.
        let argument = (admitted.argument.as_ref())
            .map(|(r#use, field)| view.column(*field, self.number(r#use)))
            .map(|column| match admitted.function.as_str() {
                "count" => stored_column(&column),
                _ => column,
            });
        let count = (admitted.count).map(|(n, r)| (self.count(n, &r), self.number(&r)));
        let default = match admitted.default {
            None => None,
            Some((LagDefault::Literal(literal), r)) => {
                let value = &view.ast.get(literal).value;
                let subject = self.number(&r);
                let literal = |value| {
                    SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral { value, subject }))
                };
                Some(
                    match held.filter(|_| !matches!(value, LiteralValue::None)) {
                        None => match value.typed(tag.as_deref().unwrap_or("")) {
                            zero if is_negative_zero(&zero) => {
                                SQLiteExpression::SQLiteScalar(Arc::new(SQLiteScalar {
                                    function: "negative_float".to_owned(),
                                    arguments: vec![literal(LiteralValue::Float(0.0))],
                                    text: false,
                                    subject,
                                }))
                            }
                            value => literal(value),
                        },
                        Some(Held::Units(scale)) => literal(
                            literal_units(value, scale.into(), Rounding::Down).ok_or(Missing)?,
                        ),
                        Some(Held::Pair(scale)) => {
                            let text = pair_constant(value, false, scale, false).ok_or(Missing)?;
                            constant(text, subject)
                        }
                    },
                )
            }
            Some((LagDefault::Parameter(parameter), r)) => Some(SQLiteExpression::SQLiteParameter(
                self.parameter(parameter, &r),
            )),
        };
        let mut partition_by = Vec::new();
        for (r#use, field) in &admitted.partitions {
            let subject = self.number(r#use);
            let column = self.window_key(field, subject)?;
            partition_by.push(self.key(column, None, subject)?);
        }
        let mut order_by = Vec::new();
        for (r#use, field, descending, nulls_first) in &admitted.orders {
            let subject = self.number(r#use);
            let column = self.window_key(field, subject)?;
            order_by.push(self.key(column, Some((*descending, *nulls_first)), subject)?);
        }
        let frame = admitted.frame.map(|(unit, start, end)| {
            let mut bound = |(kind, offset): Bound<i64>| {
                (kind, offset.map(|offset| self.count(offset, &found.policy)))
            };
            Arc::new(SQLiteFrame {
                unit,
                start: bound(start),
                end: bound(end),
                subject: self.number(&found.policy),
            })
        });
        let collate =
            matches!(admitted.function.as_str(), "min" | "max") && binary_collation(tag.as_deref());
        let subject = self.number(&found.r#ref);
        self.extreme(&admitted.function, tag.as_deref(), subject);
        let found_recipe = view.proofs.recipes.get(&found.r#ref);
        let or_zero = admitted.function == "sum" && window_sum_or_zero(view.ast, view.whole, found);
        let window = SQLiteExpression::SQLiteWindow(Arc::new(SQLiteWindow {
            function: match found_recipe.and_then(Recipe::parts) {
                Some(parts) => parts.to_owned(),
                None => accumulator(
                    admitted.function,
                    tag.as_deref(),
                    view.proofs.unproved.contains(&found.r#ref),
                ),
            },
            argument,
            count,
            default,
            partition_by,
            order_by,
            frame,
            collate,
            or_zero,
            subject,
        }));
        Ok(match found_recipe {
            Some(found) => recipe(found.clone(), vec![window], false),
            None => window,
        })
    }

    /// Notes a `min`, a `max` or a quantile of `Float`s.
    fn extreme(&mut self, function: &str, tag: Option<&str>, subject: Subject) {
        if matches!(function, "min" | "max" | "median" | "quantile") && tag == Some("Float") {
            self.float_picks.insert(subject);
        }
    }
}

/// The statement the plan admits. A test copied to an earlier SELECT can be the first
/// read of a parameter. Number by that order, as in an unguarded statement.
pub fn _expected_ast(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    contract: &SQLiteContract,
    subjects: &mut Subjects,
    early: bool,
) -> Got<SQLiteSelect> {
    let units = units(ast, plan).ok_or(Missing)?;
    let views = _View::all(ast, plan, &units, contract);
    let build = |subjects: &mut Subjects, numbers| {
        statement_of(plan, &views, contract, subjects, numbers, early)
    };
    let statement = build(subjects, IndexMap::new())?;
    if early && plan.parameters.len() > 1 {
        let mut numbers = IndexMap::new();
        let mut moved = false;
        for read in _parameters(&statement) {
            let next = numbers.len() as i64 + 1;
            moved |= *numbers.entry(read.parameter).or_insert(next) != read.number;
        }
        if moved {
            return build(subjects, numbers);
        }
    }
    Ok(statement)
}

fn statement_of(
    plan: &ProjectSQLPlan,
    views: &[_View<'_>],
    contract: &SQLiteContract,
    subjects: &mut Subjects,
    mut numbers: IndexMap<i64, i64>,
    early: bool,
) -> Got<SQLiteSelect> {
    let (last, below) = views.split_last().ok_or(Missing)?;
    let mut relations = Vec::new();
    let mut stages = BTreeSet::new();
    // The place of each SELECT among those that the statement writes.
    let mut places = Vec::new();
    for view in below {
        places.push(relations.len());
        if view.written.is_none() {
            continue;
        }
        let definition = number(subjects, &view.unit.head.r#ref);
        let mut select = _select(view, contract, subjects, &mut numbers, &places, definition)?;
        for (position, result) in select.results.iter_mut().enumerate() {
            Arc::make_mut(result).label = positional(position);
        }
        // A last column of `1` or `COUNT(*)` has no name and no type (`_View::unnamed`).
        let written = view.written.iter().flatten();
        let facts = |at: usize| view.proofs.facts.digits.get(at).copied().flatten();
        let types = (written.filter_map(|at| view.plan.exports.get(*at)))
            .zip(view.written.iter().flatten())
            .map(|(export, at)| match _type_name(export).as_deref() {
                Some("Decimal") if matches!(facts(*at), Some((_, Held::Pair(_)))) => Ok("TEXT"),
                // A relation holds the units of any other `Decimal`.
                Some("Int" | "Bool" | "Decimal" | "Duration") => Ok("INTEGER"),
                Some("Float") => Ok("REAL"),
                Some("Text" | "Date" | "Timestamp" | "Instant") => Ok("TEXT"),
                Some("Bytes" | "UUID") => Ok("BLOB"),
                None if untyped_none(export) => Ok("INTEGER"),
                _ => Err(Missing),
            })
            .collect::<Got<_>>()?;
        if is_window_stage(&view.unit.head.entry.owner().identity.declared_name) {
            stages.insert(relations.len());
        }
        relations.push(SQLiteRelation {
            materialized: false,
            joins_one: false,
            types,
            cast: BTreeSet::new(),
            select,
            definition,
        });
    }
    let scope = subjects
        .insert_full(SubjectObject::ProjectSQLPlanScope(plan.scope.clone()))
        .0;
    let mut statement = _select(last, contract, subjects, &mut numbers, &places, scope)?;
    let written = last.written.as_deref().unwrap_or_default();
    for (result, export) in statement.results.iter_mut().zip(written) {
        if let Some(Some((digits, held))) = last.proofs.facts.digits.get(*export) {
            let shown = u32::try_from(digits.scale).map_err(|_| Missing)?;
            Arc::make_mut(result).decimal = Some(Shown { held: *held, shown });
        }
    }
    statement.relations = relations;
    // The plan counts the original values. The guarded tree still goes through the SQL
    // rules, the generated limits and the independent rebuild in verify_artifact.
    ensure(size(&statement) == _View::planned(views)?)?;
    if early {
        branches::guard(&mut statement, plan, subjects)?;
    }
    test_groups(&mut statement, &stages);
    show_totals(&mut statement);
    // Inspect the original join kinds. Fencing can narrow an outer join.
    statement.page_by_key = page_by_key(&statement, last);
    fence(&mut statement);
    Ok(statement)
}

/// Never introduce a new trust requirement to shorten an order. The file
/// route already verifies these keys before it runs the statement.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn page_by_key(statement: &SQLiteSelect, view: &_View<'_>) -> bool {
    let int = |column: &SQLiteColumn| {
        view.columns
            .get(&(column.input, column.field))
            .and_then(|at| view.ports.get(*at))
            .and_then(|port| _type_name(port))
            .as_deref()
            == Some("Int")
    };
    let Some(keys) = statement.page_keys(int) else {
        return false;
    };
    let plan = view.whole;
    let Ok(relied) = crate::_project::project_premises::relied_keys(view.ast, plan, &[]) else {
        return false;
    };
    keys.iter().enumerate().all(|(alias, field)| {
        let Some(Input::Table(source)) = view.inputs.get(alias) else {
            return false;
        };
        plan.sources.iter().zip(&relied).any(|(own, keys)| {
            Arc::ptr_eq(&own.r#ref, &source.r#ref) && keys.iter().any(|key| key == &[*field])
        })
    })
}

/// One SELECT of the statement, whose clauses `subject` owns.
fn _select(
    view: &_View<'_>,
    contract: &SQLiteContract,
    subjects: &mut Subjects,
    numbers: &mut IndexMap<i64, i64>,
    places: &[usize],
    subject: Subject,
) -> Got<SQLiteSelect> {
    let plan = view.plan;
    let entries = _entries(contract, view);
    let exports = view.written.as_deref().ok_or(Missing)?;
    let mut values = BTreeMap::new();
    for (alias, input) in view.inputs[..view.rendered].iter().enumerate() {
        if let Input::Values(body) = input {
            values.insert(
                alias,
                inputs::literal_rows(plan, body, subjects).ok_or(Missing)?,
            );
        }
    }
    let mut builder = Builder {
        view,
        subjects,
        numbers,
        float_picks: BTreeSet::new(),
    };
    let distinct = match plan.distincts.as_slice() {
        [] => None,
        [d] if view.distinct_rows() => Some(builder.number(&d.r#ref)),
        _ => return Err(Missing),
    };
    let mut results = Vec::new();
    for (at, export) in (exports.iter()).filter_map(|i| Some((i, plan.exports.get(*i)?))) {
        let (subject, value) = if let Some(columns) = inputs::direct(plan) {
            let field = *view.index.get(&export.r#ref).ok_or(Missing)?;
            let key = columns.get(field).ok_or(Missing)?;
            (
                key,
                SQLiteExpression::SQLiteColumn(view.column(field, builder.number(key))),
            )
        } else {
            let (subject, output) = view.output(&export.r#ref).ok_or(Missing)?;
            let value = match output {
                Output::End(Some(End::Field(port))) => {
                    let field = *view.index.get(&port).ok_or(Missing)?;
                    SQLiteExpression::SQLiteColumn(view.column(field, builder.number(subject)))
                }
                Output::End(end) => builder.value(built(end))?,
                Output::Window(window) => builder.window(&window)?,
                Output::Expression(node) => builder.value(Built::Expression(node))?,
            };
            (subject, value)
        };
        let subject = builder.number(subject);
        if distinct.is_some() && _type_name(export).as_deref() == Some("Float") {
            builder.float_picks.insert(subject);
        }
        let value = match view.handed.contains(at) {
            true => handed(value),
            false => value,
        };
        results.push(Arc::new(SQLiteResult {
            collate: distinct.is_some() && binary_collation(_type_name(export).as_deref()),
            decimal: None,
            value,
            label: export.identity.name.clone(),
            subject,
            export: builder.number(&export.r#ref),
        }));
    }
    if view.unnamed() {
        // An aggregate returns one row, whatever its input.
        let value = if view.one_row() {
            SQLiteExpression::SQLiteAggregate(Arc::new(SQLiteAggregate {
                function: "count".to_owned(),
                argument: None,
                second_argument: None,
                remaining_arguments: Vec::new(),
                order_by: Vec::new(),
                collate: false,
                or_zero: false,
                subject,
            }))
        } else {
            SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                value: LiteralValue::Int(PyInt::from(1)),
                subject,
            }))
        };
        results.push(Arc::new(SQLiteResult {
            value,
            label: String::new(),
            collate: false,
            decimal: None,
            subject,
            export: subject,
        }));
    }
    let mut joins = Vec::new();
    for (alias, join) in (1..).zip(&view.joins) {
        let (mut on, mut latest) = (None, Vec::new());
        if view.asof(join) {
            for (earlier, joined) in view.latest(join).ok_or(Missing)?.sides {
                let mut column = |port: &Arc<Ref>| -> Got<Arc<SQLiteColumn>> {
                    let field = view.field(port).ok_or(Missing)?;
                    Ok(view.column(field, builder.number(port)))
                };
                let (earlier, joined) = (column(&earlier)?, column(&joined)?);
                latest.push(SQLiteMatch {
                    collate: builder.text(Some(&SQLiteExpression::SQLiteColumn(joined.clone())))?,
                    earlier,
                    joined,
                });
            }
        } else if let Some(node) = &join.on {
            on = Some(builder.value(Built::Expression(view.expression(node)))?);
        }
        let joined = view.inputs.get(alias).ok_or(Missing)?;
        let (table, columns) = joined.table(entries.get(alias).ok_or(Missing)?.as_ref())?;
        let (kind, _) = _join(join.kind).ok_or(Missing)?;
        let source = joined.id();
        joins.push(Arc::new(SQLiteJoin {
            kind: kind.to_owned(),
            table,
            columns,
            on,
            latest,
            subject: builder.number(&join.r#ref),
            source: builder.number(source),
        }));
    }
    let mut tests = Vec::new();
    for (join, alias) in &view.tests {
        let on = join.on.as_ref().ok_or(Missing)?;
        let subject = builder.number(&join.r#ref);
        let exists = SQLiteExpression::SQLiteExists(Arc::new(SQLiteExists {
            input: *alias as i64,
            predicate: Some(builder.value(Built::Expression(view.expression(on)))?),
            subject,
        }));
        let test = match join.kind {
            AuthoredJoinKind::Anti => SQLiteExpression::SQLiteNot(Arc::new(SQLiteNot {
                operand: exists,
                subject,
            })),
            _ => exists,
        };
        tests.push((test, on));
    }
    for filter in plan.filters.iter().filter(|f| view.role(f) == "where") {
        let predicate = Built::Expression(view.expression(&filter.predicate));
        tests.push((builder.value(predicate)?, &filter.predicate));
    }
    let mut r#where = None;
    for (right, predicate) in tests {
        r#where = Some(match r#where {
            None => right,
            Some(left) => SQLiteExpression::SQLiteLogical(Arc::new(SQLiteLogical {
                operator: "AND".to_owned(),
                left,
                right,
                subject: builder.number(predicate),
            })),
        });
    }
    // A result by its position reads the columns that the SELECT writes.
    let written = |export: usize| (exports.iter().position(|w| *w == export)).ok_or(Missing);
    let mut group_by = Vec::new();
    let mut float_keys = BTreeSet::new();
    for key in &plan.group_keys {
        let column = builder.value(Built::Key(key.clone()))?;
        if let SQLiteExpression::SQLiteColumn(read) = &column
            && let Some(field) = view.field(&key.input)
            && _type_name(&view.ports[field]).as_deref() == Some("Float")
        {
            float_keys.insert((read.input, read.field));
        }
        let subject = builder.number(&key.r#ref);
        group_by.push(builder.key(column, None, subject)?);
    }
    let having = match view.filter("satisfying") {
        None => None,
        Some(node) => Some(builder.value(Built::Expression(node))?),
    };
    let qualify = if let Some(predicate) = view.filter("qualify") {
        let q = view.qualification().ok_or(Missing)?;
        Some(SQLiteQualify {
            position: written(q.position)?,
            reference: builder.number(q.reference),
            operator: q.operator.to_owned(),
            bound: builder.value(Built::Expression(q.bound))?,
            subject: builder.number(predicate.r#ref()),
        })
    } else {
        None
    };
    let mut order_by = Vec::new();
    for item in &plan.order_items {
        let descending = item.source.direction.value() == "desc";
        let nulls_first = view.ast.get(item.source.item).null_order().is_first();
        if let Some(index) = view.ordered_position(item) {
            let subject = builder.number(&item.r#ref);
            order_by.push(Arc::new(SQLiteKey {
                value: SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                    value: LiteralValue::Int(PyInt::from(written(index)? as i64 + 1)),
                    subject,
                })),
                collate: binary_collation(_type_name(&plan.exports[index]).as_deref()),
                descending: Some(descending),
                nulls_first,
                nullable: plan.exports[index].field.effective_nullability
                    != ProjectRowFieldNullability::NonNull,
                subject,
            }));
            continue;
        }
        if let Some(node) = view.computed_key(item) {
            let mut value = builder.value(Built::Expression(node))?;
            if ordinal(&value) {
                value = SQLiteExpression::SQLiteScaled(Arc::new(SQLiteScaled {
                    subject: value.subject(),
                    operand: value,
                    power: 0,
                    limit: None,
                }));
            }
            order_by.push(Arc::new(SQLiteKey {
                value,
                collate: binary_collation(_tag(node).as_deref()),
                descending: Some(descending),
                nulls_first,
                nullable: node.value_type().nullability != EffectiveNullability::NonNull,
                subject: builder.number(&item.r#ref),
            }));
            continue;
        }
        let found = view.key(item)?;
        let column = match found {
            Some(End::Field(r#ref)) => {
                let subject = builder.number(&item.r#ref);
                SQLiteExpression::SQLiteColumn(view.column(view.index[&r#ref], subject))
            }
            found => builder.value(built(found))?,
        };
        let subject = builder.number(&item.r#ref);
        order_by.push(builder.key(column, Some((descending, nulls_first)), subject)?);
    }
    let limit = (plan.result_limits.first())
        .map(|found| {
            let value = match &found.parameter {
                None => Count::Static(found.value.ok_or(Missing)?),
                Some(read) => Count::Parameter(read.parameter.ordinal),
            };
            Ok(Arc::new(SQLiteLimit {
                value: builder.count(value, &found.r#ref),
                subject: builder.number(&found.r#ref),
            }))
        })
        .transpose()?;
    let mut nested = Vec::new();
    for (alias, input) in (view.inputs[..view.rendered].iter().enumerate()).skip(view.outer) {
        let (table, columns) = input.table(entries.get(alias).ok_or(Missing)?.as_ref())?;
        let source = builder.number(input.id());
        nested.push(Arc::new(SQLiteNested {
            table,
            columns,
            source,
        }));
    }
    let set = view
        .set()
        .map(|body| builder.set(body, exports))
        .transpose()?;
    let first = view.inputs.first().ok_or(Missing)?;
    let (table, columns) = first.table(entries.first().ok_or(Missing)?.as_ref())?;
    let reads = (view.relations())
        .map(|(alias, unit)| Ok((alias, *places.get(unit).ok_or(Missing)?)))
        .collect::<Got<_>>()?;
    // The place of an input that the SELECT does not write can go to a copy (`branches`).
    let held = || {
        (view.columns.iter()).filter(|((alias, _), _)| {
            usize::try_from(*alias).is_ok_and(|alias| alias < view.rendered)
        })
    };
    let known = held()
        .filter(|(_, port)| {
            view.ports[**port].field.effective_nullability == ProjectRowFieldNullability::NonNull
        })
        .map(|(column, _)| *column)
        .collect();
    let texts = held()
        .filter(|(_, port)| view.text(**port))
        .map(|(column, _)| *column)
        .collect();
    let mut unique = BTreeSet::new();
    for (alias, input) in (0..).zip(&view.inputs[..view.rendered]) {
        let Input::Table(source) = input else {
            continue;
        };
        for key in &source.source.active_properties.relational.keys {
            if let [value] = &key.determinants[..]
                && let [field] = &value.members[..]
                && field.effective_nullability == ProjectRowFieldNullability::NonNull
            {
                unique.insert((alias, field.field_position));
            }
        }
    }
    Ok(SQLiteSelect {
        qualify,
        values,
        set,
        distinct,
        table,
        columns,
        results,
        r#where,
        group_by,
        grouping_sets: grouping::sets_of(plan).to_vec(),
        float_keys,
        known,
        texts,
        unique,
        float_picks: std::mem::take(&mut builder.float_picks),
        having,
        planned_having: None,
        alone: false,
        order_by,
        page_by_key: false,
        page_order: Vec::new(),
        limit,
        subject,
        source: builder.number(first.id()),
        joins,
        nested,
        relations: Vec::new(),
        reads,
    })
}
