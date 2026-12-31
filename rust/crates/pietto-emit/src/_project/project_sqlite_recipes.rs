//! How each exact number of a SELECT stands, as units or in two integers, and the recipe
//! ([`Recipe`]) of each value that a single operation of SQLite does not compute: a quotient, an
//! average, a `round`, a quantile, and what is computed from one of these.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use super::*;
use pietto_semantic::semantic::aggregates::fraction_places;
use pietto_semantic::semantic::decimal_quotients::{
    self, Core, Fraction, Part, Step, round_places, unrounded,
};
use pietto_semantic::semantic::decimal_rounding::Rounding as Mode;
use pietto_sql::sql::failures::{DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW};

/// The most decimal places at which a rounded value of more than 18 digits is one INTEGER, which
/// then holds 9,223,372,036,854 before the point.
const UNIT_PLACES: i64 = 6;

/// The places from which on a number literal is a pair: those of a quotient without a `round`.
const PAIR_PLACES: u32 = 12;

/// The exact fraction that a `round` of a Decimal reads, its decimal places and its mode.
pub(super) type Round = (Fraction<Arc<Ref>>, i64, Mode);

/// How several values stand that one reader takes alike.
pub(super) fn common(values: impl IntoIterator<Item = Held>) -> Held {
    (values.into_iter()).fold(Held::Units(0), |a, b| {
        let scale = a.scale().max(b.scale());
        match a.pair() || b.pair() {
            true => Held::Pair(scale),
            false => Held::Units(scale),
        }
    })
}

/// How a literal stands: at the fewest places that hold it.
pub(super) fn literal_held(value: &LiteralValue) -> Held {
    let scale = decimals::fewest(value).and_then(|scale| u32::try_from(scale).ok());
    match scale.unwrap_or(0) {
        scale @ PAIR_PLACES.. => Held::Pair(scale),
        scale => Held::Units(scale),
    }
}

/// The pair of the literal `value`, `negated` by a sign, at `scale` places. None where no pair
/// holds it, which one that is `compared` need not be ([`quotients::constant`]).
pub(super) fn pair_constant(
    value: &LiteralValue,
    negated: bool,
    scale: u32,
    compared: bool,
) -> Option<String> {
    if !compared && literal_held(value).scale() > scale {
        return None;
    }
    let text = match value {
        LiteralValue::Int(number) => number.decimal_unlimited(),
        LiteralValue::Decimal(number) => number.format_f(),
        _ => return None,
    };
    let parts = text.split_once('.').unwrap_or((&text, ""));
    quotients::constant(negated, parts, scale, compared)
}

impl _View<'_> {
    /// How the field numbered `position` stands; an `Int` as its own units.
    pub(super) fn held(&self, position: usize) -> Held {
        let known = self.decimals.get(position).copied().flatten();
        known.map_or(Held::Units(0), |(_, held, _)| held)
    }

    /// The literal that `node` is or that the `let` which it names holds, and whether a sign
    /// negates it.
    pub(super) fn fixed(&self, node: &Arc<Ref>) -> Option<(&LiteralValue, bool)> {
        let node = self.expression(node);
        if let Some(value) = literal_of(self.ast, node) {
            return Some((value, false));
        }
        if let E::ProjectSQLUnary(e) = node {
            let (value, negated) = self.fixed(&e.operand)?;
            let sign = self.ast.get(e.expression).operator == "-";
            return Some((value, negated != sign));
        }
        let mut port = node.port()?;
        let mut carried: HashMap<&Arc<Ref>, &Arc<Ref>> = HashMap::new();
        for stage in &self.whole.stage_ports {
            carried.insert(&stage.r#ref, &stage.source);
        }
        for _ in 0..=carried.len() {
            let mut values = self.whole.let_values.iter();
            if let Some(value) = values.find(|value| value.port == *port) {
                return self.fixed(&value.expression);
            }
            port = carried.get(port)?;
        }
        None
    }

    /// What `node`, a `round` of a Decimal, rounds and how.
    pub(super) fn round(&self, node: &ProjectSQLExpression) -> Option<Round> {
        if callee_name(node) != Some("round") || _tag(node).as_deref() != Some("Decimal") {
            return None;
        }
        let [value, fixed @ ..] = arguments_of(node) else {
            return None;
        };
        let places = match fixed.first() {
            None => 0,
            Some(places) => {
                let (value, negated) = self.fixed(places)?;
                let places = int_literal(value)?;
                round_places(if negated { -places } else { places })?
            }
        };
        let mode = match fixed.get(1) {
            None => Mode::HalfAwayFromZero,
            Some(mode) => match self.fixed(mode)? {
                (LiteralValue::Str(name), false) => Mode::named(name)?,
                _ => return None,
            },
        };
        let fraction = decimal_quotients::fraction(value.clone(), &|value| self.part(value));
        Some((fraction, places, mode))
    }

    /// What the average of a group that the field numbered `position` holds was computed from.
    pub(super) fn average(&self, position: usize) -> Option<(DecimalType, Held)> {
        self.averages.get(position).copied().flatten()
    }

    /// The fields whose average a `round` of this SELECT takes, or one of a later SELECT that this
    /// one hands them on to.
    pub(super) fn totals(&self) -> HashSet<usize> {
        let rounds = (self.plan.expressions.iter())
            .filter(|node| {
                matches!(
                    self.proofs.recipes.get(node.r#ref()),
                    Some(Recipe::Mean { .. })
                )
            })
            .filter_map(|node| self.direct(self.children(node).first()?));
        let exports = (self.handed.iter()).filter_map(|export| {
            match self.output(&self.plan.exports.get(*export)?.r#ref)?.1 {
                Output::End(Some(End::Field(port))) => self.index.get(&port).copied(),
                _ => None,
            }
        });
        rounds.chain(exports).collect()
    }

    /// What one value is to the search for the quotient that a `round` takes.
    fn part(&self, value: &Arc<Ref>) -> Part<Arc<Ref>> {
        let node = self.expression(value);
        if _tag(node).as_deref() != Some("Decimal") {
            return Part::Whole;
        }
        if let Some(port) = node.port() {
            let average = match self.end(port) {
                Some(End::Aggregate(found)) => {
                    _function(self.ast, &found).as_deref() == Some("avg")
                }
                Some(End::Field(port)) => {
                    (self.index.get(&port)).is_some_and(|field| self.average(*field).is_some())
                }
                _ => false,
            };
            return match average {
                true => Part::Average(value.clone()),
                false => Part::Whole,
            };
        }
        match node {
            E::ProjectSQLBinary(e) => {
                let (left, right) = (e.left.clone(), e.right.clone());
                match self.ast.get(e.expression).operator.as_str() {
                    "/" => Part::Quotient(left, right),
                    "*" => Part::Times(left, right),
                    "+" => Part::Plus(left, right),
                    "-" => Part::Minus(left, right),
                    _ => Part::Of(vec![left, right]),
                }
            }
            E::ProjectSQLUnary(e) if self.ast.get(e.expression).operator == "-" => {
                Part::Negated(e.operand.clone())
            }
            E::ProjectSQLUnary(e) => Part::Signed(e.operand.clone()),
            E::ProjectSQLConditional(e) => {
                Part::Of(vec![e.when_true.clone(), e.when_false.clone()])
            }
            E::ProjectSQLCast(e) => Part::Of(vec![e.value.clone()]),
            E::ProjectSQLScalarCall(_) | E::ProjectSQLAggregateArgumentCall(_)
                if callee_name(node) != Some("round") =>
            {
                Part::Of(arguments_of(node).to_vec())
            }
            _ => Part::Whole,
        }
    }

    /// The nodes that a `round` takes into its one fraction, and its digits and mode: the SQL has
    /// no place of its own for any of them.
    pub(super) fn taken(&self) -> HashSet<Arc<Ref>> {
        let mut taken = HashSet::new();
        for node in &self.plan.expressions {
            let Some((fraction, ..)) = self.round(node) else {
                continue;
            };
            let [value, fixed @ ..] = arguments_of(node) else {
                continue;
            };
            let mut open = fixed.to_vec();
            while let Some(value) = open.pop() {
                let children = self.children(self.expression(&value)).into_iter();
                open.extend(children.map(|child| child.r#ref().clone()));
                taken.insert(value);
            }
            let leaves: HashSet<_> = leaves(&fraction).into_iter().collect();
            let mut open = vec![value.clone()];
            while let Some(value) = open.pop() {
                if leaves.contains(&value) {
                    continue;
                }
                match self.part(&value) {
                    Part::Quotient(left, right)
                    | Part::Times(left, right)
                    | Part::Plus(left, right)
                    | Part::Minus(left, right) => open.extend([left, right]),
                    Part::Negated(operand) | Part::Signed(operand) => open.push(operand),
                    Part::Average(_) | Part::Whole | Part::Rounded | Part::Of(_) => {}
                }
                taken.insert(value);
            }
        }
        taken
    }
}

/// The values of a fraction, in the order in which its SQL reads them.
pub(super) fn leaves(fraction: &Fraction<Arc<Ref>>) -> Vec<Arc<Ref>> {
    let core = match &fraction.core {
        Core::Quotient(left, right) => vec![left, right],
        Core::Average(value) | Core::Value(value) => vec![value],
    };
    (core.into_iter())
        .chain(fraction.steps.iter().filter_map(Step::value))
        .cloned()
        .collect()
}

impl Ranges<'_, '_> {
    /// How the exact number `node` stands in the SQL.
    pub(super) fn held(&self, node: &ProjectSQLExpression) -> Held {
        if let Some(held) = self.held.borrow().get(node.r#ref()) {
            return *held;
        }
        let held = self.stands(node);
        self.held.borrow_mut().insert(node.r#ref().clone(), held);
        held
    }

    fn stands(&self, node: &ProjectSQLExpression) -> Held {
        let view = self.view;
        if let Some(value) = literal_value(view.ast, node) {
            return literal_held(&value);
        }
        if _tag(node).as_deref() != Some("Decimal") {
            return Held::Units(0);
        }
        // A constant stands as its literal does.
        if let (E::ProjectSQLCast(_), Some((literal, _))) = (node, signed_literal(view, node)) {
            return self.held(literal);
        }
        if let Some(field) = view.direct(node).or_else(|| view.nested_field(node)) {
            return view.held(field);
        }
        if let Some(recipe) = self.recipe(node) {
            return recipe.held();
        }
        if callee_name(node) == Some("total_seconds") {
            return Held::Units(6);
        }
        let children = view.children(node);
        let parts = match node {
            E::ProjectSQLResultReference(e) => {
                return match view.end(&e.port) {
                    Some(End::Key(key)) => {
                        (view.field(&key.input)).map_or(Held::Units(0), |field| view.held(field))
                    }
                    Some(End::Aggregate(found)) => self.aggregate_held(&found),
                    _ => Held::Units(0),
                };
            }
            E::ProjectSQLCast(e) => {
                if let Some((_, scale)) =
                    declared_decimal(view.ast, view.ast.get(e.expression).target)
                {
                    return Held::Units(u32::try_from(scale).unwrap_or(0));
                }
                &children[..]
            }
            E::ProjectSQLConditional(_) => children.get(1..).unwrap_or_default(),
            _ => &children[..],
        };
        if view.arithmetic(node).as_deref() == Some("*") {
            return Held::Units(parts.iter().map(|part| self.held(part).scale()).sum());
        }
        common(parts.iter().map(|part| self.held(part)))
    }

    /// The recipe of `node`; None for a value that other SQL computes.
    pub(super) fn recipe(&self, node: &ProjectSQLExpression) -> Option<Recipe> {
        if let Some(recipe) = self.recipes.borrow().get(node.r#ref()) {
            return recipe.clone();
        }
        let recipe = self.written_by(node);
        if recipe.as_ref().is_some_and(|recipe| !recipe.fits()) {
            self.fine.borrow_mut().insert(node.r#ref().clone());
        }
        (self.recipes.borrow_mut()).insert(node.r#ref().clone(), recipe.clone());
        recipe
    }

    fn written_by(&self, node: &ProjectSQLExpression) -> Option<Recipe> {
        let view = self.view;
        let tag = _tag(node)?;
        if let Some(round) = view.round(node) {
            return self.round(node, &round);
        }
        let children = view.children(node);
        let held = |at: usize| children.get(at).map(|child| self.held(child));
        match node {
            E::ProjectSQLCast(e) => match (tag.as_str(), held(0)?) {
                ("Float", from) if _tag(children.first()?).as_deref() == Some("Decimal") => {
                    Some(Recipe::Lift(from, To::Real))
                }
                ("Decimal", value) if signed_literal(view, node).is_none() => {
                    let target = view.ast.get(e.expression).target;
                    let (precision, scale) = declared_decimal(view.ast, target)?;
                    let scale = u32::try_from(scale).ok()?;
                    let pair = value.pair() || precision > DIGITS && scale >= PAIR_PLACES;
                    pair.then_some(Recipe::Fit {
                        value,
                        precision,
                        scale,
                    })
                }
                _ => None,
            },
            E::ProjectSQLUnary(e) if tag == "Decimal" => {
                match (view.ast.get(e.expression).operator.as_str(), held(0)?) {
                    ("-", Held::Pair(scale)) => Some(Recipe::Negated(scale)),
                    _ => None,
                }
            }
            // Microseconds are whole numbers, in the quotient too.
            E::ProjectSQLBinary(e)
                if tag == "Duration" && view.ast.get(e.expression).operator == "/" =>
            {
                Some(Recipe::Quotient {
                    dividend: held(0)?,
                    divisor: held(1)?,
                    digits: self.magnitude(children.get(1)?),
                    steps: Vec::new(),
                    to: MICROSECONDS,
                })
            }
            E::ProjectSQLBinary(e) if tag == "Decimal" => {
                let (left, right) = (held(0)?, held(1)?);
                let pair = left.pair() || right.pair();
                // One INTEGER of so many places holds no more than 9,223,372 before the point.
                let fine = left.scale() + right.scale() >= PAIR_PLACES;
                match view.ast.get(e.expression).operator.as_str() {
                    "/" => Some(Recipe::Quotient {
                        dividend: left,
                        divisor: right,
                        digits: self.magnitude(children.get(1)?),
                        steps: Vec::new(),
                        to: Rounded {
                            places: self.digits(node)?.scale,
                            rounding: Mode::HalfAwayFromZero,
                            pair: true,
                            failures: DECIMAL_FAILURES,
                        },
                    }),
                    "%" => Some(Recipe::Remainder(left, right)),
                    "*" if pair || fine && self.digits(node)?.precision > DIGITS => {
                        Some(Recipe::Product(left, right))
                    }
                    operator @ ("+" | "-") if pair => Some(Recipe::Add {
                        left,
                        right,
                        minus: operator == "-",
                    }),
                    _ => None,
                }
            }
            _ => match (callee_name(node)?, held(0)?) {
                ("abs", Held::Pair(scale)) => Some(Recipe::Abs(scale)),
                ("sign", Held::Pair(scale)) => Some(Recipe::Sign(scale)),
                _ => None,
            },
        }
    }

    /// The recipe of a `round`; None for one that changes no value.
    fn round(&self, node: &ProjectSQLExpression, round: &Round) -> Option<Recipe> {
        let (view, (fraction, places, rounding)) = (self.view, round);
        let held = |value: &Arc<Ref>| self.held(view.expression(value));
        let to = Rounded {
            places: *places,
            rounding: *rounding,
            pair: self.digits(node)?.precision > DIGITS && *places > UNIT_PLACES,
            failures: DECIMAL_FAILURES,
        };
        let steps = || {
            let steps = fraction.steps.iter();
            steps
                .map(|step| step.read(|value| Some(held(value)).ok_or(())))
                .collect::<Result<Vec<_>, ()>>()
                .ok()
        };
        match &fraction.core {
            Core::Quotient(dividend, divisor) => Some(Recipe::Quotient {
                dividend: held(dividend),
                divisor: held(divisor),
                digits: self.magnitude(view.expression(divisor)),
                steps: steps()?,
                to,
            }),
            Core::Average(value) => Some(Recipe::Mean {
                value: self.averaged(&view.end(view.expression(value).port()?)?)?.1,
                steps: steps()?,
                to,
            }),
            Core::Value(value) => {
                let value = held(value);
                let pair = to.pair && value.pair();
                (*places < i64::from(value.scale()))
                    .then_some(Recipe::Round(value, Rounded { pair, ..to }))
            }
        }
    }

    /// The digits of the values whose average `end` is, and how they stand.
    pub(super) fn averaged(&self, end: &End) -> Option<(DecimalType, Held)> {
        let view = self.view;
        match end {
            End::Aggregate(found) if _function(view.ast, found).as_deref() == Some("avg") => {
                let value = view.expression(found.arguments.first()?);
                Some((self.digits(value)?, self.held(value)))
            }
            End::Field(port) => view.average(*view.index.get(port)?),
            _ => None,
        }
    }

    /// The most digits that the units of `node`, a divisor, have.
    fn magnitude(&self, node: &ProjectSQLExpression) -> i64 {
        if self.held(node).pair() {
            return i64::MAX;
        }
        let (low, high) = self.interval(node);
        let digits = low.unsigned_abs().max(high.unsigned_abs()).to_string();
        i64::try_from(digits.len()).unwrap_or(i64::MAX)
    }

    /// The digits of a Decimal `round`, `/` or `%`.
    pub(super) fn quotient_digits(&self, node: &ProjectSQLExpression) -> Option<DecimalType> {
        let view = self.view;
        let computed = if let Some((fraction, places, rounding)) = view.round(node) {
            let digits = |value: &Arc<Ref>| {
                let value = view.expression(value);
                let averaged =
                    matches!(&fraction.core, Core::Average(core) if core == value.r#ref());
                let end = averaged.then(|| view.end(value.port()?)).flatten();
                match end {
                    Some(end) => self.averaged(&end).map(|(digits, _)| digits),
                    None => self.digits(value),
                }
                .ok_or(())
            };
            fraction.read(digits).ok()?.at(places, rounding)
        } else {
            let E::ProjectSQLBinary(e) = node else {
                return None;
            };
            let (left, right) = (view.expression(&e.left), view.expression(&e.right));
            let operator = &view.ast.get(e.expression).operator;
            decimal_quotients::arithmetic(operator, self.digits(left)?, self.digits(right)?)?
        };
        if computed.is_err() {
            self.fine.borrow_mut().insert(node.r#ref().clone());
        }
        Some(computed.ok()?.digits)
    }

    /// The recipe of an aggregate of a Decimal or a `Duration`; None for one that a single call computes.
    pub(super) fn aggregate_recipe(&self, found: &ProjectSQLAggregate) -> Option<Recipe> {
        if let Some(recipe) = self.recipes.borrow().get(&found.r#ref) {
            return recipe.clone();
        }
        let recipe = self.aggregated_by(found);
        if recipe.as_ref().is_some_and(|recipe| !recipe.fits())
            && let Some(site) = found.arguments.last()
        {
            self.fine.borrow_mut().insert(site.clone());
        }
        (self.recipes.borrow_mut()).insert(found.r#ref.clone(), recipe.clone());
        recipe
    }

    fn aggregated_by(&self, found: &ProjectSQLAggregate) -> Option<Recipe> {
        let view = self.view;
        let argument = view.expression(found.arguments.first()?);
        let function = _function(view.ast, found)?;
        match _tag(argument).as_deref() {
            Some("Duration") if function == "avg" => return Some(mean_duration()),
            Some("Decimal") => {}
            _ => return None,
        }
        let (value, digits) = (self.held(argument), self.digits(argument)?);
        if !matches!(function.as_str(), "median" | "quantile") {
            return summed(&function, value, digits);
        }
        let (numerator, places) = match found.arguments.get(1) {
            None => (5, 1),
            Some(fraction) => {
                let fraction = literal_of(view.ast, view.expression(fraction))?;
                let places = match fraction {
                    LiteralValue::Int(_) => 0,
                    _ => fraction_places(fraction)?,
                };
                match literal_units(fraction, places, Rounding::Down)? {
                    LiteralValue::Int(numerator) => {
                        (numerator.decimal_unlimited().parse().ok()?, places)
                    }
                    _ => (0, i64::from(u16::MAX)), // too many places, which `fits` refuses
                }
            }
        };
        Some(Recipe::Quantile {
            value,
            numerator,
            places: u32::try_from(places).ok()?,
            pair: value.pair() || digits.precision + places > DIGITS,
        })
    }

    fn aggregate_held(&self, found: &ProjectSQLAggregate) -> Held {
        if let Some(recipe) = self.aggregate_recipe(found) {
            return recipe.held();
        }
        let argument = found.arguments.first();
        argument.map_or(Held::Units(0), |value| {
            self.held(self.view.expression(value))
        })
    }

    /// The recipe of a window over a Decimal or a `Duration` field; None for one that a single call computes.
    pub(super) fn window_recipe(&self, window: &_Window) -> Option<Recipe> {
        let field = window.argument.as_ref()?.1;
        let tag = _type_name(self.view.ports.get(field)?);
        if window.function == "avg" && tag.as_deref() == Some("Duration") {
            return Some(mean_duration());
        }
        summed(
            &window.function,
            self.view.held(field),
            self.view.digits(field)?,
        )
    }

    /// How a Decimal export stands.
    pub(super) fn export_held(&self, export: &Arc<ProjectSQLPort>) -> Held {
        let view = self.view;
        let field = |field: Option<usize>| field.map_or(Held::Units(0), |field| view.held(field));
        if inputs::direct(view.plan).is_some() {
            return field(view.index.get(&export.r#ref).copied());
        }
        match view.output(&export.r#ref).map(|(_, output)| output) {
            Some(Output::End(Some(End::Key(key)))) => field(view.field(&key.input)),
            Some(Output::End(Some(End::Field(port)))) => field(view.index.get(&port).copied()),
            Some(Output::End(Some(End::Aggregate(found)))) => self.aggregate_held(&found),
            Some(Output::Expression(node)) => self.held(node),
            Some(Output::Window(window)) => match view.window(&window) {
                Ok(Some(found)) => match self.window_recipe(&found) {
                    Some(recipe) => recipe.held(),
                    None => field(found.argument.as_ref().map(|(_, at)| *at)),
                },
                _ => Held::Units(0),
            },
            _ => Held::Units(0),
        }
    }

    /// Notes that the reader of `node` takes it as `to`, where it stands otherwise. A literal that
    /// the reader compares can have more places than `to`.
    pub(super) fn lift(&self, node: &ProjectSQLExpression, to: To, compared: bool) {
        let from = self.held(node);
        let literal = signed_literal(self.view, node).map(|(literal, _)| literal);
        let null = matches!(literal_of(self.view.ast, node), Some(LiteralValue::None));
        if null || literal.is_none() && To::Pair(from.scale()) == to && from.pair() {
            return;
        }
        let scaling = Scaling {
            scale: i64::from(from.scale()),
            power: 0,
            rounding: compared.then_some(Rounding::Between),
            limit: None,
            lift: Some((from, to)),
        };
        // The SQL writes a pair from the literal, but a REAL from the value of the whole node: only
        // a number without decimal places is the same REAL twice.
        let literal = literal.filter(|_| to != To::Real || from.scale() == 0);
        let nodes = literal.into_iter().chain([node]);
        let scaled = nodes.map(|node| (node.r#ref().clone(), scaling));
        self.scaled.borrow_mut().extend(scaled);
    }
}

/// A `Duration` rounded once to the microsecond, half away from zero.
const MICROSECONDS: Rounded = Rounded {
    places: 0,
    rounding: Mode::HalfAwayFromZero,
    pair: false,
    failures: [DURATION_DIVISION_BY_ZERO, DURATION_OVERFLOW],
};

/// The recipe of the average of `Duration`s, whole microseconds.
fn mean_duration() -> Recipe {
    Recipe::Mean {
        value: Held::Units(0),
        steps: Vec::new(),
        to: MICROSECONDS,
    }
}

/// The recipe of a sum or an average of values that stand as `value`.
fn summed(function: &str, value: Held, digits: DecimalType) -> Option<Recipe> {
    match (function, value) {
        ("avg", _) => Some(Recipe::Mean {
            value,
            steps: Vec::new(),
            to: Rounded {
                places: unrounded(Core::Average(digits)).ok()?.digits.scale,
                rounding: Mode::HalfAwayFromZero,
                pair: true,
                failures: DECIMAL_FAILURES,
            },
        }),
        ("sum", Held::Pair(scale)) => Some(Recipe::Sum(scale)),
        _ => None,
    }
}
