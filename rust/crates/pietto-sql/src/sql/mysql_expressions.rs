#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! Mirror of `pietto.sql.mysql_expressions` (`src/pietto/sql/mysql_expressions.py`, 1407 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, AggregateWindowCallIR, BetweenIR, CallIR, ComparisonIR, ConditionalIR,
    DefinitionIR, ExistsIR, ExpressionIR, FileRelationsIR, JoinKindIR, LiteralIR, NullabilityIR,
    OrderDirectionIR, RelationIR, ScriptIR, SourceSpan, StaticValue, SymbolId, SymbolNamespace,
    TypeKindIR, TypeRefIR, UnaryIR, WindowCallIR, WindowFrameBoundIR, WindowFrameBoundKindIR,
    WindowFrameExclusionIR, WindowFrameIR, WindowFrameUnitIR, WindowFunctionRoleIR,
    WindowOrderItemIR, WindowSpecIR, aggregate_call_contract, literal_is, quantile_places,
};
use pietto_semantic::semantic::model::DeclaredDigits;
use pietto_semantic::semantic::window_semantics::FrameSide;

use pietto_semantic::semantic::constants;
use pietto_semantic::semantic::decimal_types::DecimalType;

use crate::sql::decimal_recipes::{Engine, MySqlLimit, mysql_remainder_limit, remainder};
use crate::sql::decimals;
use crate::sql::expressions::{
    _approved_round_scale, _builtin_type_name, _has_builtin_type, _same_value_type,
    _signed_int_literal, extreme_zero, int_value, is_untyped_null, null_number_operand_sql,
    one_character_text_literal, or_zero, render_group_test, str_value, totals_float,
};
use crate::sql::failures::{
    MYSQL_DATE_OUT_OF_RANGE, MYSQL_DATE_RAISE, MYSQL_FLOAT_DIVISION_BY_ZERO, MYSQL_FLOAT_UNDERFLOW,
    MYSQL_INT_DIVISION_BY_ZERO, MYSQL_LPAD_RESULT_LIMIT, MYSQL_TIMESTAMP_OUT_OF_RANGE, mysql_raise,
};
use crate::sql::grouping_sets::{TOTALLED, is_flag, is_totalled};
use crate::sql::joins::{self, Brought, ConditionOf, compared_existence};
use crate::sql::latest_rows::conjuncts;
use crate::sql::mysql_collations::{Collates, TextColumns, has_key};
use crate::sql::mysql_ctes::merges;
use crate::sql::mysql_durations;
use crate::sql::mysql_edges::{self, Bound, FirstKey, Frame, Part, Running, extreme, running};
use crate::sql::mysql_filters::reads_relation;
use crate::sql::mysql_pairs::{
    Operand, PairTest, again, argument, bounded, by_own_key, is_cut_to_zero, keyless, looked_up_by,
    pair_test,
};
use crate::sql::mysql_relations::{
    Counted, KEYS, WideInts, column_digits, digits_written, narrower_values,
};
use crate::sql::mysql_render::{
    _render_text_literal, MYSQL_ROW_AFTER, MYSQL_ROW_BEFORE, apart_digits, apart_text_literal,
    mysql_error, quote, quote_qualified_identifier, render_literal,
};
use crate::sql::mysql_texts::{Standing, Texts, holds_alike_texts};
use crate::sql::mysql_times::{Spellings, is_time, needs_types, read_time, spellings};
use crate::sql::mysql_zeros::Kept;
use crate::sql::null_order::{NullOrderDialect, order_key_sql};
use crate::sql::quantiles::{self, Between};
use crate::sql::relations::{
    _exists_reads, Relations, is_window, relation_expressions, render_group_key, source_order,
};
use crate::sql::render::{
    self, EXPRESSION_OVER_LIMIT, FILE_ONE_ZERO, SqlError, SqlResultOf, decimal_literal, dropped,
    literal_precision,
};
use crate::sql::sets::mysql_columns;
use crate::sql::window_strategy::{
    _runtime_semantic_value, MYSQL_EXCLUDE_REFUSAL, MYSQL_GROUPS_OFFSET_REFUSAL,
    WindowTargetDialect, bound_distance, decide_inline_window_target, guarded_side,
    range_offset_refusal,
};

/// py: `sql/mysql_expressions.py:65`
pub const _COMPARISON_OPERATORS: &[(&str, &str)] = &[
    ("==", "="),
    ("!=", "<>"),
    ("<", "<"),
    ("<=", "<="),
    (">", ">"),
    (">=", ">="),
    ("like", "LIKE"),
    ("not like", "NOT LIKE"),
];

/// py: `sql/mysql_expressions.py:75`
pub const _BINARY_OPERATORS: &[(&str, &str)] = &[
    ("and", "AND"),
    ("or", "OR"),
    ("+", "+"),
    ("-", "-"),
    ("*", "*"),
    ("/", "/"),
    ("%", "%"),
];

/// py: `sql/mysql_expressions.py:84`
pub const _UNARY_OPERATORS: &[(&str, &str)] = &[("+", "+"), ("-", "-"), ("not", "NOT ")];

/// py: `sql/mysql_expressions.py:89`
pub const _FUNCTION_NAMES: &[(&str, &str)] = &[
    ("lower", "LOWER"),
    ("upper", "UPPER"),
    ("trim", "TRIM"),
    ("len", "CHAR_LENGTH"),
    ("replace", "REPLACE"),
    ("abs", "ABS"),
    ("sign", "SIGN"),
];

/// py: `sql/mysql_expressions.py:98`
pub const _FUNCTION_ARITIES: &[(&str, i64)] = &[
    ("lower", 1),
    ("upper", 1),
    ("trim", 1),
    ("len", 1),
    ("nullif", 2),
    ("substr", 3),
    ("replace", 3),
    ("matches", 2),
    ("contains", 2),
    ("starts_with", 2),
    ("ends_with", 2),
    ("abs", 1),
    ("sign", 1),
    ("date_of", 1),
    ("year", 1),
    ("month", 1),
    ("day", 1),
    ("hour", 1),
    ("minute", 1),
    ("second", 1),
    ("microsecond", 1),
    ("quarter", 1),
    ("weekday", 1),
    ("day_of_year", 1),
    ("iso_year", 1),
    ("iso_week", 1),
    ("lpad", 3),
    ("add_months", 2),
    ("months_between", 2),
];

/// The functions whose value has the type of the first argument. MySQL takes a bare NULL there for a
/// binary text, which it computes with in binary64 and gives no collation.
const KEEPS_TYPE: &[&str] = &[
    "lower", "upper", "trim", "nullif", "substr", "replace", "abs", "lpad",
];

/// py: `sql/mysql_expressions.py:120`
pub const _NUMERIC_AGGREGATE_NAMES: &[(&str, &str)] = &[("sum", "SUM"), ("avg", "AVG")];

/// py: `sql/mysql_expressions.py:124`
pub const _SUPPORTED_NUMERIC_AGGREGATE_ARGUMENT_TYPES: &[&str] = &["Int", "Float", "Decimal"];

/// py: `sql/mysql_expressions.py:125`
pub const _EXTREMA_AGGREGATE_NAMES: &[(&str, &str)] = &[("min", "MIN"), ("max", "MAX")];

/// py: `sql/mysql_expressions.py:129`
pub const _SUPPORTED_EXTREMA_AGGREGATE_ARGUMENT_TYPES: &[&str] = &[
    "Int",
    "Float",
    "Decimal",
    "Date",
    "Timestamp",
    "Instant",
    "Duration",
];

/// py: `sql/mysql_expressions.py:132`
pub const _SUPPORTED_COUNT_DISTINCT_ARGUMENT_TYPES: &[&str] = &[
    "Bool",
    "Int",
    "Float",
    "Decimal",
    "Text",
    "Date",
    "Timestamp",
    "Instant",
    "UUID",
    "Duration",
];

/// py: `sql/mysql_expressions.py:135`
pub const _COUNT_DISTINCT_TRANSFORM_NAMES: &[&str] = &["lower", "trim"];

/// py: `sql/mysql_expressions.py:136`
pub const _COUNT_EXPRESSION_CALL_NAMES: &[&str] = &["lower", "trim", "len"];

/// py: `sql/mysql_expressions.py:137`
pub const _WINDOW_FUNCTION_NAMES: &[(&str, &str)] = &[
    ("row_number", "ROW_NUMBER"),
    ("rank", "RANK"),
    ("dense_rank", "DENSE_RANK"),
    ("percent_rank", "PERCENT_RANK"),
    ("cume_dist", "CUME_DIST"),
    ("ntile", "NTILE"),
    ("lag", "LAG"),
    ("lead", "LEAD"),
    ("first_value", "FIRST_VALUE"),
    ("last_value", "LAST_VALUE"),
    ("nth_value", "NTH_VALUE"),
];

/// py: `sql/mysql_expressions.py:150`
pub const _ZERO_ARGUMENT_WINDOW_FUNCTIONS: &[&str] = &[
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
];

/// py: `sql/mysql_expressions.py:153`
pub const _SIGNED_WINDOW_FUNCTIONS: &[&str] = &["row_number", "rank", "dense_rank", "ntile"];

/// py: `sql/mysql_expressions.py:154`
/// The number each calendar part reads: the text before its value and after it.
pub const _DATE_PARTS: &[(&str, (&str, &str))] = &[
    ("year", ("YEAR(", ")")),
    ("month", ("MONTH(", ")")),
    ("day", ("DAY(", ")")),
    ("hour", ("HOUR(", ")")),
    ("minute", ("MINUTE(", ")")),
    ("second", ("SECOND(", ")")),
    ("microsecond", ("MICROSECOND(", ")")),
    ("quarter", ("QUARTER(", ")")),
    ("weekday", ("WEEKDAY(", ")")),
    ("day_of_year", ("DAYOFYEAR(", ")")),
    // Mode 3 counts ISO weeks.
    ("iso_year", ("YEARWEEK(", ", 3) DIV 100")),
    ("iso_week", ("WEEK(", ", 3)")),
];

/// py: `sql/mysql_expressions.py:155`
pub const _COMPOUND_CALLS: &[&str] = &["contains", "starts_with", "ends_with"];

/// py: `sql/mysql_expressions.py:303`
pub const _NUMBER_SQL_TYPES: &[(&str, &str)] = &[
    ("Int", "SIGNED"),
    ("Decimal", "DECIMAL"),
    ("Float", "DOUBLE"),
    ("Duration", "SIGNED"),
];

fn lookup<T: Copy>(table: &[(&str, T)], key: &str) -> Option<T> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
}

pub(crate) fn int_literal(expression: &ExpressionIR) -> Option<i128> {
    match expression {
        ExpressionIR::LiteralIR(literal) => match literal.value {
            StaticValue::Int(value) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

fn callable_symbol(callee: &str) -> SymbolId {
    SymbolId {
        namespace: SymbolNamespace::Callable,
        name: callee.to_owned(),
    }
}

pub fn is_builtin(expression: &ExpressionIR, name: &str) -> bool {
    _builtin_type_name(expression) == Some(name)
}

/// The outputs of a file's relations that MySQL may know as constants, as it merges the CTE
/// that writes one.
pub type Constants = HashMap<Arc<SymbolId>, HashSet<String>>;

/// What an expression that names a field or an output does not hold, for the file being emitted.
#[derive(Default)]
pub struct Facts {
    constants: Constants,
    /// A range can read a checked operation through a merged column.
    failing: Constants,
    /// The outputs that MySQL computes once and that hold an `any` (`known_late`).
    late: Constants,
    /// The outputs that have one value in all rows, which MySQL knows once it has merged their
    /// relations.
    fixed: Constants,
    /// The outputs that have one value in all rows, as no outer JOIN makes them None in some, and by
    /// relation the ones whose row an outer JOIN of it can leave out.
    unfilled: Constants,
    missed: HashMap<String, HashSet<Arc<SymbolId>>>,
    /// How many tables MySQL reads for one read of each relation that it merges, where an `any` may
    /// read its own three times (`rerun_sql`).
    reads: HashMap<Arc<SymbolId>, usize>,
    /// What each relation of the statement being written brings into its reader.
    brought: HashMap<Arc<SymbolId>, Brought>,
    /// The outputs that are a number which MySQL does not cut (`is_near_zero`).
    uncut: Constants,
    /// What MySQL compares the Decimal columns as, by the relation that owns them: a field has its
    /// declared digits.
    numbers: HashMap<(String, String), Operand>,
    /// The columns that hold a `row_number`, `rank` or `dense_rank`.
    ranks: HashSet<(String, String)>,
    /// `mysql_ctes::alone` of the statement being written.
    alone: HashSet<String>,
    /// `mysql_ctes::run_again` of the statement being written.
    again: HashSet<String>,
    /// Whether MySQL runs the SELECT being written over one relation.
    single: bool,
    /// A grouped SUM can store partial sums in a temporary table.
    grouped: bool,
    /// The digits of the Int and Decimal columns, in a file that `computes_ints`.
    digits: HashMap<(String, String), Counted>,
    computes_ints: bool,
    /// How each relation writes its texts beside times, and whether those of the statement being
    /// written need their types.
    times: HashMap<Arc<SymbolId>, Spellings>,
    types_times: bool,
    has_outer_join: bool,
    /// Whether MySQL may read an index in an order for the statement being written
    /// (`Ctes::zeros_in_order`).
    reads_in_order: bool,
    /// The columns of the statement being written that have a value without Pietto's failures, by
    /// the relation that owns them, with the name of that one.
    unshown: Unshown,
    /// The relation being written, whose outputs its own clauses read by name alone.
    reader: String,
    /// The texts of the statement being written.
    pub texts: Texts,
    /// The labels of each `enum` of the file, in the order of its declaration.
    pub enums: HashMap<String, Vec<String>>,
    /// Its Text columns.
    text_columns: TextColumns,
    /// The steps of its walks with a limit, which MySQL has to store.
    pub steps: HashSet<Arc<SymbolId>>,
}

/// `Facts::steps` of a file: the walks' own relations that join the step before to the edges, and
/// that another step reads.
pub fn walk_steps(relations: &Relations, blocks: &FileRelationsIR) -> HashSet<Arc<SymbolId>> {
    let step = |item: &&Arc<RelationIR>| {
        blocks.walk_layers.contains(&item.name)
            && item.joins.iter().any(|join| join.kind == JoinKindIR::Inner)
    };
    let steps: Vec<_> = relations.values().filter(step).collect();
    let read =
        |item: &&&Arc<RelationIR>| (steps.iter()).any(|next| next.source.target == item.symbol);
    let read = steps.iter().filter(read);
    read.map(|item| item.symbol.clone()).collect()
}

/// Whether a relation is one of `Facts::steps`.
pub fn is_walk_step(relation: &SymbolId) -> bool {
    FACTS.with_borrow(|facts| facts.steps.contains(relation))
}

/// `Facts::enums` of a file.
pub fn enum_labels(script_ir: &ScriptIR) -> HashMap<String, Vec<String>> {
    (script_ir.definitions.iter())
        .filter_map(|definition| match definition {
            DefinitionIR::EnumIR(item) => Some((item.name.clone(), item.members.clone())),
            _ => None,
        })
        .collect()
}

thread_local! {
    static FACTS: RefCell<Facts> = RefCell::default();
    static PLACE: Cell<Place> = const { Cell::new(Place::Key(Kept::True)) };
    /// Where the expression being written stands in a condition; None in an output or a key.
    static STANDING: Cell<Option<Standing>> = const { Cell::new(Some(Standing::TOP)) };
    static RERUN: RefCell<Option<Rerun>> = const { RefCell::new(None) };
    /// Whether the condition being written is that of an `any` whose rows MySQL can store with a key.
    static KEYED: Cell<bool> = const { Cell::new(false) };
    /// Where the expression being written stands, in a statement that writes texts apart.
    static TEXT_PLACE: Cell<TextPlace> = const { Cell::new(TextPlace::Other) };
}

/// A subquery that MySQL runs again for each row outside, whose condition is being written: an `any`,
/// or the search of an asof JOIN. Or one that it joins to such a subquery or makes an antijoin of, in
/// which each `any` runs again.
#[derive(Default)]
struct Rerun {
    /// The name of its rows; None where MySQL joins them.
    binding: Option<String>,
    /// Its rows, as a FROM names them.
    rows: String,
    /// Whether it is a second subquery, which reads the rows that a lookup misses, or stands in one:
    /// then its own `any` stand once, and the SQL grows by one copy with each level of them.
    second: bool,
    /// Whether it may have a second subquery.
    repeats: bool,
    /// Whether it reads its rows in an order.
    ordered: bool,
    /// `reads_any` of its condition.
    reads_any: bool,
    /// When its lookups may miss a row, each a condition on the row outside.
    misses: Vec<String>,
}

/// Where a test stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Where MySQL may answer it from a key or a hash, with the answer that keeps a row.
    Key(Kept),
    /// Beside `or` in a condition that it keeps a row by, where MySQL has no hash and may answer it from a
    /// key for each row of another table.
    Or,
    /// Beside the operator of another comparison, as in `(a = b) = c`.
    Compared,
    /// Where it is computed as it stands.
    Value,
}

/// Where an expression stands, for the writing of the texts in it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TextPlace {
    /// In no text.
    Other,
    /// In a value or a test whose collation a column gives, or in a test of no texts.
    Column,
    /// In a text without a column, written apart.
    Apart,
    /// In a text without a column that stands beside one, written plain.
    Plain,
}

/// The tables that MySQL reads at most for one read of a relation that a second subquery reads too: the
/// reads multiply with each relation that tests its rows by an `any` over the one before.
const MOST_READS: usize = 100;

/// `render` with `facts` at hand.
pub fn with_facts<T>(facts: &mut Facts, render: impl FnOnce() -> T) -> T {
    let mut swap = || FACTS.with_borrow_mut(|held| std::mem::swap(held, facts));
    swap();
    let rendered = render();
    swap();
    rendered
}

/// `render` with the outputs of `relation` at hand by name alone.
pub fn with_reader<T>(relation: &str, render: impl FnOnce() -> T) -> T {
    let swap = |name| FACTS.with_borrow_mut(|facts| std::mem::replace(&mut facts.reader, name));
    let before = swap(relation.to_owned());
    let rendered = render();
    swap(before);
    rendered
}

/// Holds what MySQL compares the columns of `owner` as, each of them the value of an expression,
/// and which of them hold a rank; whether that is new.
pub fn hold_numbers<'a>(
    owner: &str,
    columns: impl IntoIterator<Item = (&'a str, &'a ExpressionIR)>,
) -> bool {
    let (mut numbers, mut ranks, mut digits) = (Vec::new(), Vec::new(), Vec::new());
    for (name, value) in columns {
        let column = (owner.to_owned(), name.to_owned());
        ranks.push((column.clone(), is_rank(value)));
        if computes_ints() && (is_builtin(value, "Int") || is_builtin(value, "Decimal")) {
            digits.push((column.clone(), column_digits(value)));
        }
        if is_builtin(value, "Decimal") {
            numbers.push((column, decimal(value)));
        }
    }
    FACTS.with_borrow_mut(|facts| {
        let new = (numbers.into_iter()).fold(false, |new, (column, operand)| {
            facts.numbers.insert(column, operand) != Some(operand) || new
        });
        let new = (digits.into_iter()).fold(new, |new, (column, digits)| {
            facts.digits.insert(column, digits) != Some(digits) || new
        });
        (ranks.into_iter()).fold(new, |new, (column, rank)| {
            let changed = if rank {
                facts.ranks.insert(column)
            } else {
                facts.ranks.remove(&column)
            };
            changed || new
        })
    })
}

/// Holds `mysql_ctes::alone` of the statement being written.
pub fn hold_alone(relations: HashSet<String>) {
    FACTS.with_borrow_mut(|facts| facts.alone = relations);
}

/// Holds what the relations of the statement being written, each after the ones it reads, bring into their
/// readers: nothing where MySQL has `stored` the rows.
pub fn hold_brought(statement: &[&Arc<RelationIR>], stored: &dyn Fn(&RelationIR) -> bool) {
    FACTS.with_borrow_mut(|facts| {
        facts.brought.clear();
        for relation in statement.iter().filter(|relation| !stored(relation)) {
            let brought = facts.brings(relation);
            facts.brought.insert(relation.symbol.clone(), brought);
        }
    });
}

/// Holds the Text columns of the statement being written.
pub fn hold_text_columns(columns: TextColumns) {
    FACTS.with_borrow_mut(|facts| facts.text_columns = columns);
}

pub fn hold_text_key(owner: &str, name: &str) {
    FACTS.with_borrow_mut(|facts| facts.text_columns.hold_key(owner, name));
}

pub fn hold_text_ports(name: &str, fields: &[(String, ExpressionIR)]) {
    FACTS.with_borrow_mut(|facts| facts.text_columns.hold_ports(name, fields));
}

/// `TextColumns::gives_collated` in the statement being written.
pub fn gives_collated(relation: &SymbolId, output: &str) -> bool {
    FACTS.with_borrow(|facts| facts.text_columns.gives_collated(relation, output))
}

/// `TextColumns::digest` in the statement being written.
pub fn text_columns(relation: &RelationIR) -> u64 {
    FACTS.with_borrow(|facts| facts.text_columns.digest(relation))
}

/// Holds `mysql_ctes::run_again` of the statement being written.
pub fn hold_again(relations: HashSet<String>) {
    FACTS.with_borrow_mut(|facts| facts.again = relations);
}

/// Whether a relation is one of `mysql_ctes::run_again` of the statement being written.
pub fn runs_again(relation: &str) -> bool {
    FACTS.with_borrow(|facts| facts.again.contains(relation))
}

/// Whether a relation is one of `mysql_ctes::alone` of the statement being written.
pub fn runs_alone(relation: &str) -> bool {
    FACTS.with_borrow(|facts| facts.alone.contains(relation))
}

/// The inputs and grouping of the SELECT being written.
pub fn with_select<T>(single: bool, grouped: bool, render: impl FnOnce() -> T) -> T {
    let swap = |single, grouped| {
        FACTS.with_borrow_mut(|facts| {
            let before = (facts.single, facts.grouped);
            (facts.single, facts.grouped) = (single, grouped);
            before
        })
    };
    let before = swap(single, grouped);
    let rendered = render();
    swap(before.0, before.1);
    rendered
}

/// Whether an expression is a `row_number`, `rank` or `dense_rank`, or a column that holds one.
pub(super) fn is_rank(expression: &ExpressionIR) -> bool {
    match expression {
        ExpressionIR::WindowCallIR(call) => {
            matches!(&*call.identity.name, "row_number" | "rank" | "dense_rank")
        }
        _ => column(expression).is_some_and(|(owner, name)| {
            FACTS.with_borrow(|facts| {
                let owner = owner.map_or(&facts.reader, |owner| &owner.name);
                facts.ranks.contains(&(owner.clone(), name.to_owned()))
            })
        }),
    }
}

/// The operator of a test for the first row of a ranking. No rank is below 1, and for `= 1` MySQL
/// would build an index over the whole relation that stores the ranks, which only a JOIN needs.
fn first_rank(comparison: &ComparisonIR) -> Option<&'static str> {
    let first = |value| int_literal(value) == Some(1);
    let single = |rank| is_rank(rank) && FACTS.with_borrow(|facts| facts.single);
    match &*comparison.operator {
        "==" if first(&comparison.right) && single(&comparison.left) => Some("<="),
        "==" if first(&comparison.left) && single(&comparison.right) => Some(">="),
        _ => None,
    }
}

/// `declared` are the digits of the source fields, where the caller has them.
pub fn file_facts(relations: &Relations, declared: Option<&DeclaredDigits>) -> Facts {
    let mut facts = Facts {
        numbers: (declared.into_iter().flatten())
            .map(|(field, held)| {
                let digits = Some((held.precision, held.scale));
                (field.clone(), Operand::Decimal(digits))
            })
            .collect(),
        digits: (declared.into_iter().flatten())
            .map(|(field, held)| {
                let digits = (held.precision, held.scale, WideInts::Columns);
                (field.clone(), Ok(digits))
            })
            .collect(),
        computes_ints: (relations.values())
            .flat_map(|relation| source_order(relation_expressions(relation)))
            .any(|item| is_builtin(&item, "Int") && computes_int(&item)),
        ..Facts::default()
    };
    let sets: Vec<_> = (relations.values())
        .filter_map(|relation| mysql_columns(relation))
        .collect();
    facts.hold(&relations.values().chain(&sets).collect::<Vec<_>>());
    facts
}

impl Facts {
    /// Holds what the outputs of `relations` are, which read each other and those held before. The
    /// relations have names apart; one held before may have the name of one of them.
    pub fn hold(&mut self, relations: &[&Arc<RelationIR>]) {
        for relation in relations {
            for held in [
                &mut self.constants,
                &mut self.failing,
                &mut self.late,
                &mut self.uncut,
                &mut self.fixed,
                &mut self.unfilled,
            ] {
                held.remove(&relation.symbol);
            }
            self.reads.remove(&relation.symbol);
            let missed = relation.inputs.iter().filter(|input| {
                let mut joins = relation.joins.iter();
                joins.any(|join| join.null_extends.contains(&input.ordinal))
            });
            let missed = missed.map(|input| input.target.clone()).collect();
            self.missed.insert(relation.name.clone(), missed);
            let texts = spellings(relation);
            self.times.insert(relation.symbol.clone(), texts);
        }
        hold_outputs(&mut self.constants, relations, |_, output, constants| {
            may_be_constant(output, constants)
        });
        hold_outputs(&mut self.late, relations, |_, output, late| {
            known_late(output, &self.constants, late)
        });
        hold_outputs(&mut self.uncut, relations, |_, output, uncut| {
            number_literal(output).is_some() && !is_near_zero(output) || is_output_of(output, uncut)
        });
        let merged: Vec<_> = (relations.iter().copied())
            .filter(|relation| merges(relation, &|_| false))
            .collect();
        hold_outputs(&mut self.failing, &merged, |_, output, failing| {
            range_failure(output, failing)
        });
        hold_outputs(&mut self.fixed, &merged, |_, output, fixed| {
            is_literal(output) || is_computed_once(output, &|read| is_output_of(read, fixed))
        });
        // An `any` beside a field leaves the other outputs as they are, and MySQL merges the relation where
        // that field stands in a null test which it folds.
        let alike: Vec<_> = (relations.iter().copied())
            .filter(|relation| merges(relation, &|_| true))
            .collect();
        hold_outputs(&mut self.unfilled, &alike, |relation, output, unfilled| {
            let missed = self.missed.get(&relation.name);
            missed.is_some_and(|missed| has_one_value(output, unfilled, missed))
        });
        // A relation may read one that the file writes after it.
        while merged.iter().fold(false, |new, relation| {
            let of = |target: &Arc<SymbolId>| self.reads.get(target).copied().unwrap_or(1);
            let rows: usize = match &relation.inputs[..] {
                [] => of(&relation.source.target),
                inputs => inputs.iter().map(|input| of(&input.target)).sum(),
            };
            let tests = _exists_reads(relation);
            let tests: usize = tests.iter().map(|test| 3 * of(&test.target)).sum();
            let reads = (rows + tests).min(MOST_READS + 1);
            self.reads.insert(relation.symbol.clone(), reads) != Some(reads) || new
        }) {}
        with_facts(self, || {
            while relations.iter().fold(false, |new, relation| {
                let outputs = (relation.projections.iter())
                    .filter_map(|output| Some((output.name.as_deref()?, &output.expression)));
                hold_numbers(&relation.name, outputs) || new
            }) {}
        });
    }
}

impl Facts {
    fn brought_by(&self, relation: &SymbolId) -> Brought {
        self.brought.get(relation).copied().unwrap_or_default()
    }

    /// What the SELECT of a relation brings into the one that MySQL merges it into.
    fn brings(&self, relation: &RelationIR) -> Brought {
        let of = |read: &SymbolId| self.brought_by(read);
        let conditions = (relation.filter.iter().map(|filter| &filter.expression)).chain(
            relation
                .joins
                .iter()
                .filter(|join| !joins::is_outer(join.kind))
                .filter_map(|join| join.condition.as_ref()),
        );
        let tests =
            conditions.map(|condition| joins::brought(condition, ConditionOf::Statement, &of));
        let joined = Brought {
            table: !relation.joins.is_empty(),
            antijoin: false,
        };
        let inputs = relation.inputs.iter().map(|input| of(&input.target));
        (tests.chain(inputs)).fold(joined.with(of(&relation.source.target)), Brought::with)
    }
}

/// Holds whether the statement that `relations` make gives its texts beside times their types.
pub fn hold_times(relations: &[&Arc<RelationIR>]) {
    FACTS.with_borrow_mut(|facts| {
        let found = (relations.iter()).filter_map(|relation| facts.times.get(&relation.symbol));
        facts.types_times = needs_types(&found.flatten().copied().collect());
    });
}

/// Whether the statement being written gives its texts beside times their types.
pub fn types_times() -> bool {
    FACTS.with_borrow(|facts| facts.types_times)
}

/// A text beside a `Date` or a `Timestamp` as the value that it spells, where the statement gives
/// it that type.
fn typed_time(operand: &ExpressionIR, beside: &ExpressionIR) -> Option<ExpressionIR> {
    let kind = _builtin_type_name(beside).filter(|kind| matches!(*kind, "Date" | "Timestamp"))?;
    let ExpressionIR::LiteralIR(literal) = operand else {
        return None;
    };
    let StaticValue::Str(text) = &literal.value else {
        return None;
    };
    let value = types_times().then(|| read_time(kind, text))??;
    Some(ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        value,
        ..(**literal).clone()
    })))
}

/// Holds the outputs of `relations` that `finds` names, given the relation and those that are held.
fn hold_outputs(
    held: &mut Constants,
    relations: &[&Arc<RelationIR>],
    finds: impl Fn(&RelationIR, &ExpressionIR, &Constants) -> bool,
) {
    let mut new = true;
    // A relation may read one that the file writes after it.
    while new {
        new = false;
        for relation in relations {
            let found: Vec<_> = (relation.projections.iter())
                .filter(|output| finds(relation, &output.expression, held))
                .filter_map(|output| output.name.clone())
                .collect();
            if !found.is_empty() {
                let names = held.entry(relation.symbol.clone()).or_default();
                let known = names.len();
                names.extend(found);
                new |= names.len() > known;
            }
        }
    }
}

/// Whether a column is one of `outputs`.
fn is_output_of(read: &ExpressionIR, outputs: &Constants) -> bool {
    column(read).is_some_and(|(owner, name)| {
        owner.is_some_and(|owner| outputs.get(owner).is_some_and(|names| names.contains(name)))
    })
}

/// Whether a value is the same in each row of its relation, as it reads only columns `unfilled` of
/// relations that are not `missed`.
// shortcut: one that a relation reads twice counts as missed where one of the two is; tell them apart by
// their input once a SELECT over a derived table (`_full_outer_stage`) keeps its number.
fn has_one_value(
    value: &ExpressionIR,
    unfilled: &Constants,
    missed: &HashSet<Arc<SymbolId>>,
) -> bool {
    let is_missed = |read: &ExpressionIR| {
        column(read).is_some_and(|(owner, _)| owner.is_some_and(|owner| missed.contains(owner)))
    };
    is_literal(value)
        || is_computed_once(value, &|read| {
            is_output_of(read, unfilled) && !is_missed(read)
        })
}

/// Whether MySQL computes the value once for all rows, but not before it groups them, since it
/// holds an `any`, a `now()` or a column that does. `COUNT(DISTINCT x)` then counts one row where it
/// is NULL. A null test of another column is a constant, as MySQL folds that of a NOT NULL one.
fn known_late(expression: &ExpressionIR, constants: &Constants, late: &Constants) -> bool {
    let is_late = |read: &ExpressionIR| is_output_of(read, late);
    is_computed_once(&without_null_tests(expression), &|read| {
        is_late(read) || is_output_of(read, constants)
    }) && (_ir_nodes(vec![expression.clone()]).iter()).any(|node| match node {
        ExpressionIR::ExistsIR(_) => true,
        ExpressionIR::CallIR(call) => call.callee == "now",
        _ => is_late(node),
    })
}

/// The outputs of a relation that MySQL may compute once for all rows as `known_late` says.
pub(super) fn late_outputs(relation: &Arc<SymbolId>) -> HashSet<String> {
    FACTS.with_borrow(|facts| facts.late.get(relation).cloned().unwrap_or_default())
}

/// An expression with a literal in the place of each null test.
fn without_null_tests(expression: &ExpressionIR) -> ExpressionIR {
    match expression {
        ExpressionIR::IsNullIR(test) => ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span: test.span.clone(),
            value_type: test.value_type.clone(),
            value: StaticValue::Bool(test.negated),
        })),
        _ => expression.map_expression_fields(without_null_tests),
    }
}

/// Whether MySQL may know the value when it resolves the statement: it reads no column, or only
/// in a null test, which MySQL folds for a NOT NULL column.
fn may_be_constant(expression: &ExpressionIR, constants: &Constants) -> bool {
    match expression {
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => {
            is_output_of(expression, constants)
        }
        ExpressionIR::IsNullIR(_) => true,
        ExpressionIR::AggregateCallIR(_)
        | ExpressionIR::WindowCallIR(_)
        | ExpressionIR::AggregateWindowCallIR(_)
        | ExpressionIR::ExistsIR(_) => false,
        _ => (expression.expression_fields().into_iter())
            .all(|part| may_be_constant(part, constants)),
    }
}

/// Whether `-` of the operand is written `0 - x`: MySQL types `-x` of a constant below zero as a
/// DECIMAL, which passes the end of a signed 64-bit Int without an error. Another operand keeps
/// `-`, since `0 - x` of an UNSIGNED column fails.
fn negates_constant(operand: &ExpressionIR) -> bool {
    (is_builtin(operand, "Int") || is_builtin(operand, "Duration"))
        && int_value(operand).is_none_or(|value| value < 0)
        && FACTS.with_borrow(|facts| may_be_constant(operand, &facts.constants))
}

/// py: `sql/mysql_expressions.py:158`: one supported Semantic IR expression as MySQL SQL.
pub fn render_mysql_expression(expression: &ExpressionIR) -> SqlResultOf<String> {
    _render_mysql_expression(expression, false)
}

/// `render_mysql_expression` of an output or a key, in which MySQL makes no `any` a semijoin.
pub fn render_mysql_value(expression: &ExpressionIR) -> SqlResultOf<String> {
    render_mysql_output(expression, false)
}

pub(super) fn render_mysql_output(expression: &ExpressionIR, direct: bool) -> SqlResultOf<String> {
    let before = PLACE.replace(Place::Key(Kept::Any));
    let standing = STANDING.replace(None);
    let sql = render_operand(expression, false, direct);
    PLACE.set(before);
    STANDING.set(standing);
    sql
}

/// py: `sql/mysql_expressions.py:164`
pub fn _render_mysql_expression(expression: &ExpressionIR, nested: bool) -> SqlResultOf<String> {
    render_operand(expression, nested, false)
}

/// A direct result and the operands of exact integer arithmetic can keep more than 65 digits.
/// A stored value or a sort key cannot. Test it before MySQL silently replaces it by 65 nines.
fn render_operand(expression: &ExpressionIR, nested: bool, direct: bool) -> SqlResultOf<String> {
    render_conjunct(expression, nested, direct, None)
}

/// MySQL may scan every pair of rows. Test the exact endpoints before computing a
/// lookup bound on each such pair. Only AND passes the bounds on to its parent.
fn render_conjunct(
    expression: &ExpressionIR,
    nested: bool,
    direct: bool,
    bounds: Option<&mut String>,
) -> SqlResultOf<String> {
    let (before, around, standing) = (PLACE.get(), TEXT_PLACE.get(), STANDING.get());
    PLACE.set(place(expression, before));
    TEXT_PLACE.set(text_place(expression, around));
    let operator = match expression {
        ExpressionIR::BinaryIR(binary) => &*binary.operator,
        ExpressionIR::UnaryIR(unary) => &*unary.operator,
        _ => "",
    };
    STANDING.set(standing.map(|stands| stands.within(operator)));
    let sql = render::expression(over_limit, || match mysql_checked(expression) {
        // A window call is an output column alone, so `output_sql` guards it.
        Some(digits) if !is_window(expression) => {
            let sql = expression_sql(expression, false, None)?;
            Ok(if UNSHOWN.get() {
                // CAST warns of a value outside the type.
                decimal_cast(&format!("({sql}) * 0"), digits)
            } else if may_be_integer(expression, digits) {
                guarded_decimal(&format!("{sql}{AS_DECIMAL}"), digits)
            } else {
                guarded_decimal(&sql, digits)
            })
        }
        _ if !direct && !UNSHOWN.get() && wide_integer(expression) => {
            let sql = expression_sql(expression, false, None)?;
            Ok(checked_integer(&sql))
        }
        _ => expression_sql(expression, nested, bounds),
    });
    PLACE.set(before);
    TEXT_PLACE.set(around);
    STANDING.set(standing);
    sql
}

/// Where the parts of `expression` stand, where it stands `around`.
fn text_place(expression: &ExpressionIR, around: TextPlace) -> TextPlace {
    // Each part of a flag is a key, written as the GROUP BY writes it.
    let flag = matches!(expression, ExpressionIR::AggregateCallIR(call) if is_flag(call));
    if flag || !FACTS.with_borrow(|facts| facts.texts.apart()) {
        return TextPlace::Other;
    }
    let column = |part: &ExpressionIR| joins_column(part, &has_collation);
    if may_be_text(expression) {
        if matches!(around, TextPlace::Apart | TextPlace::Plain) {
            return around;
        }
        if !column(expression) {
            // MySQL converts plain texts to the character set of a column that they stand beside.
            return if around == TextPlace::Column && !holds_alike(expression) {
                TextPlace::Plain
            } else {
                TextPlace::Apart
            };
        }
    }
    let tests = matches!(
        expression,
        ExpressionIR::ComparisonIR(_) | ExpressionIR::MembershipIR(_) | ExpressionIR::BetweenIR(_)
    );
    let beside = |part: &&ExpressionIR| {
        if may_be_text(part) {
            column(part)
        } else {
            tests
        }
    };
    if !is_window(expression) && expression.expression_fields().iter().any(beside) {
        TextPlace::Column
    } else {
        TextPlace::Other
    }
}

/// Whether MySQL may compare a value as a text.
pub fn may_be_text(expression: &ExpressionIR) -> bool {
    match literal_value(expression) {
        Some(value) => matches!(value, StaticValue::Str(_)),
        None => is_builtin(expression, "Text") || is_other_text(expression),
    }
}

/// Whether a value may be a text though its type is another one: an enum, a column of a source
/// without a shape, or a type whose values a Text literal spells and MySQL does not convert, as it
/// does for a time. A column gives it its collation.
pub fn is_other_text(expression: &ExpressionIR) -> bool {
    !is_literal(expression)
        && matches!(
            _builtin_type_name(expression),
            Some("Any" | "UUID" | "Bytes" | "Json") | None
        )
}

/// Whether a value that may be a text has the collation of a column, where `known` says whether a
/// field, by its owner and its name, has one.
pub fn joins_column(expression: &ExpressionIR, known: &dyn Fn(Option<&str>, &str) -> bool) -> bool {
    any_collation(expression, &mut |part| match part {
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => {
            column(part).is_none_or(|(owner, name)| known(owner.map(|owner| &*owner.name), name))
        }
        _ => is_other_text(part),
    })
}

/// The leaves from which a text can take its collation.
pub(super) fn any_collation(
    expression: &ExpressionIR,
    test: &mut dyn FnMut(&ExpressionIR) -> bool,
) -> bool {
    let mut any = |parts: &[ExpressionIR]| parts.iter().any(|part| any_collation(part, test));
    match expression {
        ExpressionIR::ConditionalIR(node) => {
            any_collation(&node.when_true, test) || any_collation(&node.when_false, test)
        }
        ExpressionIR::CallIR(call) => match call.callee.as_str() {
            "concat" | "coalesce" => any(&call.arguments),
            // Also REPLACE and NULLIF keep their first argument's collation.
            _ => any(call.arguments.get(..1).unwrap_or_default()),
        },
        ExpressionIR::WindowCallIR(call) => any(&call.arguments),
        // A key of the group: no other aggregate has a text.
        ExpressionIR::AggregateCallIR(call) => any(&call.arguments),
        _ => test(expression),
    }
}

/// Whether a field has a column's collation in the statement being written. One of a derived table
/// that the emitter adds has it, as MySQL stores each such table.
fn has_collation(owner: Option<&str>, name: &str) -> bool {
    FACTS.with_borrow(|facts| (facts.texts).is_column(owner.unwrap_or(&facts.reader), name))
}

/// Whether a value holds a literal that MySQL may take for another one of the statement.
fn holds_alike(expression: &ExpressionIR) -> bool {
    let mut parts = source_order(vec![expression.clone()]);
    FACTS.with_borrow(|facts| {
        parts.any(|part| match literal_value(&part) {
            Some(StaticValue::Str(text)) => facts.texts.alike(text),
            _ => false,
        })
    })
}

/// The place of a test in `expression`, or of `expression` itself, where `expression` stands at
/// `before`. MySQL looks for keys under AND, OR and NOT only: it computes a test in a CASE, in an
/// argument or beside another operator as it stands.
fn place(expression: &ExpressionIR, before: Place) -> Place {
    match (expression, before) {
        // `condition_sql` gives its condition a place.
        (ExpressionIR::ExistsIR(_), _) => before,
        (ExpressionIR::BinaryIR(binary), Place::Key(kept)) => match (&*binary.operator, kept) {
            ("and", Kept::True) | ("or", Kept::False) => before,
            ("or", Kept::True) => Place::Or,
            ("and" | "or", _) => Place::Key(Kept::Any),
            _ => Place::Value,
        },
        (ExpressionIR::BinaryIR(binary), Place::Or) => match &*binary.operator {
            "and" | "or" => before,
            _ => Place::Value,
        },
        (ExpressionIR::UnaryIR(unary), Place::Key(kept)) if unary.operator == "not" => {
            Place::Key(kept.negated())
        }
        (ExpressionIR::UnaryIR(unary), Place::Or) if unary.operator == "not" => {
            Place::Key(Kept::Any)
        }
        (ExpressionIR::UnaryIR(unary), _) if unary.operator == "not" => before,
        (ExpressionIR::CallIR(call), Place::Key(_) | Place::Or) if call.callee == "same_value" => {
            before
        }
        // `tested` gives the operands their own place.
        (
            ExpressionIR::ComparisonIR(_)
            | ExpressionIR::MembershipIR(_)
            | ExpressionIR::BetweenIR(_),
            _,
        ) => before,
        _ => Place::Value,
    }
}

/// A Decimal value that may not fit `digits`, in that type: MySQL's CAST gives the largest value of
/// the type instead, with a warning, and JSON_VALUE fails (1690). It reads the value once, so that
/// the SQL of nested operations does not multiply. It reads a BIGINT UNSIGNED past 2^63 - 1 as 2^64
/// less: `may_be_integer`.
fn guarded_decimal(value: &str, DecimalType { precision, scale }: DecimalType) -> String {
    format!(
        "JSON_VALUE(CAST({value} AS JSON), _utf8mb4'$' RETURNING DECIMAL({precision}, {scale}) ERROR ON ERROR)"
    )
}

pub(super) fn wide_integer(value: &ExpressionIR) -> bool {
    computes_ints()
        && is_builtin(value, "Int")
        && (computes_int(value)
            || matches!(value, ExpressionIR::BinaryIR(op) if op.operator == "%")
            || matches!(value, ExpressionIR::UnaryIR(op) if matches!(op.operator.as_str(), "+" | "-"))
            || matches!(value, ExpressionIR::CallIR(call) if matches!(call.callee.as_str(), "abs" | "coalesce"))
            || matches!(value, ExpressionIR::ConditionalIR(_)))
        && !digits_written(value).is_ok_and(|(precision, ..)| precision <= 65)
}

// server fault: decimal-product-sort
fn checked_integer(sql: &str) -> String {
    // JSON_VALUE reads an unsigned BIGINT as signed. Keep the promotion integral even at 65 digits.
    guarded_decimal(
        &format!("({sql}) + CAST(0 AS DECIMAL(1, 0))"),
        DecimalType {
            precision: 65,
            scale: 0,
        },
    )
}

/// Whether MySQL can compute a Decimal as an integer: a value without places, since an integer
/// column can be declared as a Decimal, or the conversion of one or of an Int. A total and what a
/// recipe rounds are DECIMALs.
fn may_be_integer(expression: &ExpressionIR, digits: DecimalType) -> bool {
    match expression {
        ExpressionIR::UnaryIR(unary) if unary.operator == TESTED => {
            may_be_integer(&unary.operand, digits)
        }
        ExpressionIR::CastIR(cast) => {
            digits.scale == 0 || decimals::operand(&cast.value).is_none_or(|from| from.scale == 0)
        }
        ExpressionIR::AggregateCallIR(_) => false,
        _ => digits.scale == 0 && decimals::rounding(expression).is_none(),
    }
}

/// Makes a DECIMAL of an integer, whatever its type, and keeps its value.
// server fault: unsigned-number-in-json-value
pub(crate) const AS_DECIMAL: &str = " + 0.0";

fn decimal_cast(sql: &str, digits: DecimalType) -> String {
    let DecimalType { precision, scale } = digits;
    format!("CAST({sql} AS DECIMAL({precision}, {scale}))")
}

/// The type to convert an output column to, unless its SQL already has it: that of a value that may
/// not fit (`guarded_decimal`), and that of a quotient or an average (`exact_fraction`). A window
/// call is an output column alone, so its SQL has neither.
pub(crate) fn output_type(expression: &ExpressionIR) -> Option<DecimalType> {
    let value = guarded_value(expression);
    decimals::output_type(value).filter(|_| {
        is_window(value)
            || decimals::checked(value).is_none() && decimals::rounding(value).is_none()
    })
}

/// The value under a guard of `filter_guards`, which has its type, or the expression itself. A NULL of
/// the guard has a place that no value in the source has.
fn guarded_value(expression: &ExpressionIR) -> &ExpressionIR {
    match expression {
        ExpressionIR::ConditionalIR(node)
            if is_guard(node) || *node.when_false.span() == no_place() =>
        {
            &node.when_true
        }
        _ => expression,
    }
}

/// The digits of values that MySQL adds up within the 65 that it stores, fewer than 10^8 of them,
/// as the running total of an AVG does, which no type tests.
const ADDED_DIGITS: i64 = 57;

/// `decimals::checked`, and the type of an operation whose digits pass what MySQL computes, past
/// which it drops decimal places, or `ADDED_DIGITS`.
fn mysql_checked(expression: &ExpressionIR) -> Option<DecimalType> {
    if matches!(expression, ExpressionIR::UnaryIR(unary) if unary.operator == TESTED) {
        return expression.value_type().digits.0;
    }
    decimals::checked(expression).or_else(|| {
        let digits = decimals::operation_type(expression).filter(|_| computes_ints())?;
        // Its own recipe or CAST converts such a value, and would clamp what its operands pass.
        let passes = |value: &ExpressionIR| {
            let typed = decimals::operand(value);
            typed.is_some_and(|typed| !holds_whole(value, typed))
        };
        if let Some(rounded) = decimals::rounding(expression) {
            let wide = Cell::new(false);
            let _ = rounded.digits_by(|value| {
                wide.set(wide.get() || passes(value));
                decimals::operand(value)
            });
            return wide.get().then_some(digits);
        }
        if let ExpressionIR::CastIR(cast) = expression {
            return (!holds_whole(&cast.value, digits)).then_some(digits);
        }
        let count = |value: &ExpressionIR| {
            let (precision, scale, _) = digits_written(value).ok()?;
            Some(DecimalType { precision, scale })
        };
        let fits = count(expression).is_some_and(|digits| digits.precision <= ADDED_DIGITS)
            && match expression {
                ExpressionIR::BinaryIR(node) => {
                    decimals::mysql_words(&node.operator, &node.left, &node.right, count, |_| false)
                        .is_some_and(|words| words <= 9)
                }
                _ => true,
            };
        (!fits).then_some(digits)
    })
}

/// Whether the type has as many digits before the point as the value can need in MySQL.
fn holds_whole(value: &ExpressionIR, typed: DecimalType) -> bool {
    digits_written(value).is_ok_and(|(most, at, _)| most - at <= typed.precision - typed.scale)
}

/// The digits of an Int that reads a `sum` of Ints and can pass an Int's 19, a DECIMAL to MySQL.
pub(crate) fn wide_sum(value: &ExpressionIR) -> Option<DecimalType> {
    if !computes_ints() || !is_builtin(value, "Int") {
        return None;
    }
    let (precision, scale, _) = (digits_written(value).ok())
        .filter(|&(precision, _, ints)| ints == WideInts::Sums && precision > 19)?;
    Some(DecimalType { precision, scale })
}

/// The type to which a CAST converts an output column of the type `digits` and clamps no value. A
/// Decimal type counts 19 digits for an Int, and MySQL computes a `sum` of Ints, and may compute a
/// product of source columns, as a DECIMAL that passes them. None where the value reads such a sum,
/// or needs more digits than MySQL stores: its conversion must be tested.
pub(crate) fn cast_type(expression: &ExpressionIR, digits: DecimalType) -> Option<DecimalType> {
    if !computes_ints() {
        return Some(digits);
    }
    let (precision, scale, ints) = digits_written(expression).ok()?;
    let whole = precision - scale;
    if whole <= digits.precision - digits.scale {
        return Some(digits);
    }
    let precision = whole + digits.scale;
    (ints == WideInts::Columns && precision <= 65).then_some(DecimalType {
        precision,
        ..digits
    })
}

/// Whether the conversion of an output column can fail.
fn output_raises(expression: &ExpressionIR) -> bool {
    mysql_checked(expression).is_none()
        && decimals::output_type(expression)
            .is_some_and(|digits| cast_type(expression, digits).is_none())
}

/// The relation with the operator `TESTED` on each output whose conversion can fail, so that
/// `filter_guards` guards it. MySQL computes an aggregate and a window after every condition of the
/// relation, and `output_sql` tests them.
pub fn test_outputs(relation: &mut Arc<RelationIR>) {
    let raises = |value: &ExpressionIR| {
        output_raises(value)
            && !source_order(vec![value.clone()])
                .any(|item| matches!(item, ExpressionIR::AggregateCallIR(_)) || is_window(&item))
    };
    if !(relation.projections.iter()).any(|item| raises(&item.expression)) {
        return;
    }
    for item in &mut Arc::make_mut(relation).projections {
        if raises(&item.expression) {
            let tested = marked(TESTED, &item.expression);
            Arc::make_mut(item).expression = tested;
        }
    }
}

/// The relation without what `test_outputs` adds to it.
pub fn authored(relation: &RelationIR) -> RelationIR {
    let mut relation = relation.clone();
    for item in &mut relation.projections {
        if let ExpressionIR::UnaryIR(unary) = &item.expression
            && unary.operator == TESTED
        {
            let output = unary.operand.clone();
            Arc::make_mut(item).expression = output;
        }
    }
    relation
}

/// The SQL of an output column: a computed Decimal has its Pietto type, not MySQL's own of the
/// arithmetic, the CASE and the SUM.
pub(crate) fn output_sql(expression: &ExpressionIR, sql: String) -> String {
    let value = guarded_value(expression);
    match (decimals::output_type(value), mysql_checked(value)) {
        (None, _) => sql,
        (Some(digits), Some(_)) if is_window(value) => guarded_decimal(&sql, digits),
        (Some(_), Some(_)) => sql,
        // The recipe has converted it, or the call.
        (Some(_), None)
            if !is_window(value) && decimals::rounding(value).is_some()
                || matches!(value, ExpressionIR::CallIR(call) if call.callee == "total_seconds") =>
        {
            sql
        }
        (Some(digits), None) => match cast_type(value, digits) {
            Some(cast) => decimal_cast(&sql, cast),
            None => guarded_decimal(&sql, digits),
        },
    }
}

/// The exact SQL of a Decimal `/`, `%`, `avg` or `round`, which MySQL's own operators round, by a
/// session variable, before Pietto does; None for any other value. `over` is the window of an
/// average.
fn exact_fraction(expression: &ExpressionIR, over: &str) -> SqlResultOf<Option<String>> {
    let write = |value: &ExpressionIR| _render_mysql_expression(value, true);
    if let Some(digits) = expression.value_type().digits.0.filter(|_| UNSHOWN.get()) {
        let divides = |value: &ExpressionIR| {
            source_order(vec![value.clone()]).any(|item| divides_decimal(&item))
        };
        let zero = match expression {
            ExpressionIR::BinaryIR(node) if divides_decimal(expression) => {
                format!("{} * 0 + {} * 0", write(&node.left)?, write(&node.right)?)
            }
            ExpressionIR::CallIR(call) if call.arguments.first().is_some_and(divides) => {
                format!("{} * 0", write(&call.arguments[0])?)
            }
            _ => String::new(),
        };
        if !zero.is_empty() {
            return Ok(Some(decimal_cast(&zero, digits)));
        }
    }
    if let Some(([left, right], digits)) = decimals::remainder(expression) {
        let zero = decimals::can_be_zero(right);
        let [left, right] = [left, right].map(|value| decimals::leaf(value, write(value)?));
        let (left, right) = (left?, right?);
        refuse_limit(
            "remainder",
            mysql_remainder_limit(left.digits, right.digits),
            ROUND_FIRST,
        )?;
        return Ok(Some(remainder(Engine::MySql, &left, &right, digits, zero)));
    }
    // A window that is a column of its own comes back with its OVER text.
    let direct = is_window(expression) && over.is_empty();
    let Some(rounded) = decimals::rounding(expression).filter(|_| !direct) else {
        return Ok(None);
    };
    let recipe = rounded.recipe(write, |average| {
        let window = is_window(average);
        if window && over.is_empty() {
            return Err(mysql_error(
                "MySQL aggregate windows are direct projections",
            ));
        }
        let sum = decimals::sum_of(average).ok_or_else(decimals::uncounted)?;
        let count = format!("COUNT({}){over}", write(&sum.arguments[0])?);
        let sum = _render_aggregate_call(&sum, window)?;
        Ok([format!("{sum}{over}"), count])
    })?;
    let (places, rounding) = (rounded.places, rounded.rounding);
    let (kind, fewer) = match expression {
        ExpressionIR::BinaryIR(_) => ("quotient", ", or keep fewer places, round(a / b, 6)"),
        ExpressionIR::CallIR(_) => ("rounded value", ", or keep fewer places"),
        _ => (
            "average",
            ", or keep fewer places of values of at most 46 digits, round(avg(x), 6)",
        ),
    };
    let limit = rounded.mysql_limit(places);
    let (limit, recipe) = if matches!(limit, Some(MySqlLimit::Words(_)))
        && rounded.staged_average()
        && let Some(units) = recipe.mysql_units(places, rounding)
    {
        (None, units)
    } else {
        (limit, recipe)
    };
    // Fewer places help only where the digits before the point leave them a word.
    let enough = limit.is_some() && rounded.mysql_limit(6).is_none();
    // `refuse_clamped_sums` refuses the average of wider values with any places.
    let wide = (rounded.mean_of())
        .and_then(|value| value.value_type().digits.0)
        .is_some_and(|digits| digits.precision > 46);
    let narrower = |places| {
        let digits = (limit.as_ref())
            .filter(|_| wide || !enough)
            .and_then(|_| rounded.mysql_widest(places))?;
        Some(narrower_values(digits.precision, digits.scale))
    };
    let fewest = narrower(6).map(|way| format!("keep fewer places, such as 6, and {way}"));
    let way = narrower(places)
        .or(fewest)
        .unwrap_or_else(|| format!("{ROUND_FIRST}{}", if enough { fewer } else { "" }));
    refuse_limit(kind, limit, &way)?;
    let sql = recipe.rounded(Engine::MySql, places, rounding);
    // MySQL gives its own quotient a type by `div_precision_increment`, and clamps a key or a
    // stored value to it. `guarded_decimal` converts one that may not fit.
    Ok(Some(match expression.value_type().digits.0 {
        Some(digits) if over.is_empty() && mysql_checked(expression).is_none() => {
            decimal_cast(&sql, digits)
        }
        _ => sql,
    }))
}

const ROUND_FIRST: &str = "round an operand first, round(x, n)";

fn refuse_limit(kind: &str, limit: Option<MySqlLimit>, way: &str) -> SqlResultOf<()> {
    Err(mysql_error(match limit {
        None => return Ok(()),
        Some(MySqlLimit::Places(places)) => {
            format!(
                "MySQL holds at most 30 decimal places: this {kind} needs {places}; {ROUND_FIRST}"
            )
        }
        Some(MySqlLimit::Words(words)) => format!(
            "MySQL computes Decimals in nine words of nine digits and loses decimal places without an error past them: this {kind} needs {words}; {way}"
        ),
    }))
}

fn over_limit() -> SqlError {
    mysql_error(EXPRESSION_OVER_LIMIT)
}

fn expression_sql(
    expression: &ExpressionIR,
    nested: bool,
    bounds: Option<&mut String>,
) -> SqlResultOf<String> {
    let mut here = String::new();
    let bounds = bounds.unwrap_or(&mut here);
    if let Some(sql) = exact_fraction(expression, "")? {
        return Ok(if nested { format!("({sql})") } else { sql });
    }
    let mut sql = match expression {
        ExpressionIR::AnyFieldIR(field) => {
            let name = read_name(expression, &field.name);
            return quote_qualified_identifier(&[field.binding.clone(), name]);
        }
        // It is not NULL for a missing row either.
        ExpressionIR::ExistsIR(_) if UNSHOWN.get() => return Ok("NULL".to_owned()),
        ExpressionIR::ExistsIR(exists) => {
            let parts = match &exists.connector {
                None => vec![exists.target.name.clone()],
                Some(connector) => {
                    let table = match connector.arguments.as_slice() {
                        [StaticValue::Str(table)]
                            if connector.name == "mysql.table" && !table.is_empty() =>
                        {
                            table
                        }
                        _ => return Err(mysql_error("Scalar ANY requires mysql.table(Text)")),
                    };
                    let parts: Vec<String> = table.split('.').map(str::to_owned).collect();
                    if parts.len() > 2 || parts.iter().any(String::is_empty) {
                        return Err(mysql_error(
                            "Scalar ANY table name must be <table> or <schema>.<table>",
                        ));
                    }
                    parts
                }
            };
            let rows = format!(
                "{} AS {}",
                quote_qualified_identifier(&parts)?,
                quote(&exists.binding, "relation identifier")?
            );
            return existence_sql(exists, rows);
        }
        ExpressionIR::LiteralIR(literal) => {
            return match &literal.value {
                StaticValue::Str(text) => text_literal(text),
                StaticValue::Decimal(value) => Ok(decimal_literal(
                    value,
                    literal_precision(literal),
                    "DECIMAL",
                )),
                value => render_literal(value),
            };
        }
        ExpressionIR::FieldRefIR(field) => {
            let name = read_name(expression, &field.name);
            if field.qualifier.is_empty() {
                return quote(&name, "column identifier");
            }
            let mut parts = field.qualifier.clone();
            parts.push(name);
            return quote_qualified_identifier(&parts);
        }
        ExpressionIR::AggregateCallIR(call) => {
            let sql = _render_aggregate_call(call, false)?;
            let sum = call.function == "one_zero"
                || totals_float(&call.function, &call.arguments) && !call.or_zero;
            return Ok(if nested && sum {
                format!("({sql})")
            } else {
                sql
            });
        }
        ExpressionIR::AggregateWindowCallIR(call) => {
            if nested {
                return Err(mysql_error(
                    "MySQL aggregate windows are direct projections",
                ));
            }
            return render_mysql_aggregate_window_call(call, None, None);
        }
        ExpressionIR::WindowCallIR(call) => {
            if nested {
                return Err(mysql_error(
                    "MySQL window calls are supported only as direct projections",
                ));
            }
            return render_mysql_window_call(call, None);
        }
        ExpressionIR::CallIR(call) => {
            let sql = _render_call(call)?;
            return Ok(
                if nested && _COMPOUND_CALLS.contains(&call.callee.as_str()) {
                    format!("({sql})")
                } else {
                    sql
                },
            );
        }
        ExpressionIR::ConditionalIR(guard) if is_guard(guard) => {
            let part = |part| _render_mysql_expression(part, false);
            let (value, bare) = (part(&guard.when_true)?, part(&guard.when_false)?);
            return Ok(format!("IF({}, {value}, {bare})", part(&guard.condition)?));
        }
        ExpressionIR::ConditionalIR(conditional) => {
            let condition = _render_mysql_expression(&conditional.condition, true)?;
            // The values that the test has computed where each branch is read, as those of
            // `max(a, b)`. MySQL may know that `b` is not NULL without computing it, and reads the
            // second value of a comparison only where the first is not NULL.
            let (met, unmet): (Vec<&ExpressionIR>, Vec<&ExpressionIR>) =
                match &conditional.condition {
                    ExpressionIR::ComparisonIR(test) => {
                        (vec![&test.left, &test.right], vec![&test.left])
                    }
                    ExpressionIR::IsNullIR(test) if test.negated => (vec![], vec![&test.value]),
                    _ => (vec![], vec![]),
                };
            let integer = is_builtin(expression, "Int");
            let when_true = branch_sql(&conditional.when_true, &met, integer)?;
            let when_false = branch_sql(&conditional.when_false, &unmet, integer)?;
            format!(
                "CASE WHEN {condition} THEN {} ELSE {} END",
                _number_operand(expression, &conditional.when_true, when_true),
                _number_operand(expression, &conditional.when_false, when_false)
            )
        }
        ExpressionIR::MembershipIR(membership) => {
            if membership.options.is_empty() {
                _render_mysql_expression(&membership.value, true)?;
                return Ok(if membership.negated { "TRUE" } else { "FALSE" }.to_owned());
            }
            let operator = if membership.negated { "NOT IN" } else { "IN" };
            let operands: Vec<_> = std::iter::once(&membership.value)
                .chain(&membership.options)
                .collect();
            // MySQL reads IN of one option as `=`.
            let test = match (membership.options.len(), membership.negated) {
                (1, false) => "==",
                (1, true) => "!=",
                _ => "in",
            };
            tested(test, &operands, |sql| {
                format!("{} {operator} ({})", sql[0], sql[1..].join(", "))
            })?
        }
        ExpressionIR::CastIR(cast) => {
            let from_int = is_builtin(&cast.value, "Int");
            let from_number = from_int || is_builtin(&cast.value, "Decimal");
            let target = &cast.target;
            let to = |name: &str| {
                target.canonical_kind == TypeKindIR::Builtin && target.canonical_name == name
            };
            if from_number && to("Decimal") {
                if mysql_checked(expression).is_some() {
                    return render_operand(&cast.value, nested, true);
                }
                let Some(DecimalType { precision, scale }) =
                    decimals::conversion(cast).map_err(mysql_error)?
                else {
                    return _render_mysql_expression(&cast.value, nested);
                };
                return Ok(format!(
                    "CAST({} AS DECIMAL({precision}, {scale}))",
                    _render_mysql_expression(&cast.value, false)?
                ));
            } else if from_number && to("Float") {
                format!(
                    "CAST({} AS DOUBLE)",
                    render_operand(&cast.value, true, true)?
                )
            } else if from_int && to("Text") {
                let number = _render_mysql_expression(&cast.value, true)?;
                match TEXT_PLACE.get() {
                    // The collation of `apart_text_literal`.
                    TextPlace::Apart => apart_digits(&number),
                    // A cast has the connection's collation as a column has its own.
                    TextPlace::Plain => format!("CONCAT({number})"),
                    _ => format!("CAST({number} AS CHAR)"),
                }
            } else {
                return Err(mysql_error("MySQL SQL has no such conversion yet"));
            }
        }
        ExpressionIR::ComparisonIR(comparison) => {
            let operator = match first_rank(comparison) {
                Some(operator) => operator,
                None => {
                    _supported_operator(_COMPARISON_OPERATORS, &comparison.operator, "comparison")?
                }
            };
            let mut sql = tested_with_bounds(
                bounds,
                &comparison.operator,
                &[&comparison.left, &comparison.right],
                |sql| format!("{} {operator} {}", sql[0], sql[1]),
            )?;
            if matches!(comparison.operator.as_str(), "like" | "not like") {
                sql.push_str(" ESCAPE '!'");
            }
            sql
        }
        ExpressionIR::IsNullIR(test) => {
            let operator = if test.negated {
                "IS NOT NULL"
            } else {
                "IS NULL"
            };
            format!(
                "{} {operator}",
                _render_mysql_expression(&test.value, true)?
            )
        }
        ExpressionIR::BetweenIR(between) => {
            let (value, lower, upper) = (&between.value, &between.lower, &between.upper);
            let low_first = lower_must_run(between);
            let split = is_split(between);
            if split || (low_first || upper_can_be_skipped(between)) && can_pair(between) {
                // Each comparison needs its own type and constant guards. In particular
                // MySQL can cut -0.001 to zero beside a DECIMAL(10,2) column.
                let test =
                    |a, op, b| tested(op, &[a, b], |sql| format!("{} {op} {}", sql[0], sql[1]));
                let low = if !split || low_first {
                    test(lower, "<=", value)?
                } else {
                    test(value, ">=", lower)?
                };
                format!("{low} AND {}", test(value, "<=", upper)?)
            } else {
                tested("between", &[value, lower, upper], |sql| {
                    format!("{} BETWEEN {} AND {}", sql[0], sql[1], sql[2])
                })?
            }
        }
        ExpressionIR::UnaryIR(unary) if unary.operator == TESTED => {
            return _render_mysql_expression(&unary.operand, false);
        }
        ExpressionIR::UnaryIR(unary) if unary.operator == NOT_SHOWN => {
            let outer = UNSHOWN.replace(true);
            let sql = repeated(|| _render_mysql_expression(&unary.operand, nested));
            UNSHOWN.set(outer);
            return sql;
        }
        ExpressionIR::UnaryIR(unary) => {
            let mut operator = _supported_operator(_UNARY_OPERATORS, &unary.operator, "unary")?;
            if operator == "-" && negates_constant(&unary.operand) {
                operator = "CAST(0 AS SIGNED) - ";
            }
            let mut operand = render_operand(&unary.operand, true, is_builtin(expression, "Int"))?;
            // A negative literal gets parentheses: `--` may start a comment.
            if operand.starts_with(['-', '+']) {
                operand = format!("({operand})");
            }
            if UNSHOWN.get() && operator != "NOT " && is_builtin(expression, "Int") {
                format!("{operand} * 0")
            } else {
                format!("{operator}{operand}")
            }
        }
        ExpressionIR::BinaryIR(binary) if binary.operator == "and" => {
            let left = render_conjunct(&binary.left, true, false, Some(bounds))?;
            let right = render_conjunct(&binary.right, true, false, Some(bounds))?;
            format!("{left} AND {right}")
        }
        ExpressionIR::BinaryIR(binary) => {
            if let Some(sql) = mysql_durations::binary(binary, UNSHOWN.get())? {
                return Ok(sql);
            }
            if binary.operator == "%" && is_builtin(expression, "Float") {
                return Err(mysql_error("MySQL Float remainder is not qualified"));
            }
            let mut operator = _supported_operator(_BINARY_OPERATORS, &binary.operator, "binary")?;
            if _is_integer_division(expression) {
                // MySQL `/` of integers is DECIMAL; DIV truncates toward zero as
                // PostgreSQL's integer `/` does.
                operator = "DIV";
            }
            // `bare` operands stand where the guard has computed them.
            let operand = |operand: &ExpressionIR| -> SqlResultOf<String> {
                let direct = matches!(operator, "+" | "-" | "*" | "%");
                let sql = render_operand(operand, true, direct)?;
                Ok(_number_operand(expression, operand, sql))
            };
            let bare = |part: &ExpressionIR| repeated(|| operand(part));
            let (left, right) = (operand(&binary.left)?, operand(&binary.right)?);
            if UNSHOWN.get() && is_builtin(expression, "Int") | is_builtin(expression, "Float") {
                let sql = format!("{left} * 0 + {right} * 0");
                return Ok(if nested { format!("({sql})") } else { sql });
            }
            let guarded = divides_guarded(expression);
            let divided = |divisor: &str| {
                if guarded && operator == "DIV" {
                    // A BIGINT `DIV 1` fails the smallest Int.
                    format!("{left} DIV CAST({divisor} AS DECIMAL(65, 0))")
                } else {
                    format!("{left} {operator} {divisor}")
                }
            };
            if REPEATING.get() {
                divided(&right)
            } else if guarded {
                // MySQL does not read the divisor of a NULL dividend as a DECIMAL: the test holds
                // the guards of the divisor.
                let failure = format!("{right} = 0 AND {} IS NOT NULL", bare(&binary.left)?);
                checked(
                    &[(failure, MYSQL_INT_DIVISION_BY_ZERO)],
                    &divided(&bare(&binary.right)?),
                )
            } else if operator == "/" && is_builtin(expression, "Float") {
                let (x, y) = (bare(&binary.left)?, bare(&binary.right)?);
                let copies = left.len() + right.len() + 3 * x.len() + 2 * y.len();
                render::fits(copies, over_limit)?;
                guarded_quotient([&left, &right], [&x, &y])
            } else if multiplies_guarded(expression) {
                let (x, y) = (bare(&binary.left)?, bare(&binary.right)?);
                let copies = left.len() + right.len() + 2 * (x.len() + y.len());
                render::fits(copies, over_limit)?;
                let failure = format!("({}) = 0 AND {x} <> 0 AND {y} <> 0", divided(&right));
                checked(&[(failure, MYSQL_FLOAT_UNDERFLOW)], &format!("{x} * {y}"))
            } else {
                divided(&right)
            }
        }
        ExpressionIR::ExpressionIRBase(_) => {
            return Err(mysql_error(format!(
                "Unsupported MySQL expression IR node: {}",
                expression.class_name()
            )));
        }
    };
    sql.push_str(&here);
    Ok(if nested { format!("({sql})") } else { sql })
}

/// The SQL of an `any` over `rows`. MySQL makes a semijoin or an antijoin only of one that a condition
/// holds by itself, and not of each (`joins::reruns`). It runs another one, and each `any` in it, again
/// for each row outside, where a lookup finds the rows of a test that an `Any` has; where that may miss
/// one, a second subquery reads every row. A comparison with 0 keeps an `any` in there from being a
/// semijoin, in which MySQL could look either side of such a test up by the other, or store the rows
/// with a key of one; in an antijoin it also reads the rows of a semijoin one by one.
fn existence_sql(any: &ExistsIR, rows: String) -> SqlResultOf<String> {
    let predicate = compared_existence(&any.predicate, false, ConditionOf::Any);
    let exists = |condition: String| format!("EXISTS (SELECT 1 FROM {rows} WHERE {condition})");
    let joined = matches!(PLACE.get(), Place::Key(Kept::True | Kept::False));
    let semijoin = PLACE.get() == Place::Key(Kept::True);
    let second = RERUN.with_borrow(|outer| outer.as_ref().map(|outer| outer.second));
    let inside = second.is_some() || FACTS.with_borrow(|facts| facts.again.contains(&facts.reader));
    // For a test beside `or` MySQL reads the whole table in a subquery that it runs again, and uses
    // the indexes in a semijoin.
    if joined && !reruns(any, semijoin) && (!inside || is_beside_or(&predicate)) {
        let hashed = (inside || !semijoin).then(|| Rerun {
            second: second.unwrap_or_default(),
            reads_any: any_around() || reads_any(&predicate),
            ..Rerun::default()
        });
        let keyed = has_key(&any.predicate, &any.binding);
        let (condition, _) = with_key(keyed, || condition_sql(&predicate, hashed))?;
        return Ok(exists(condition));
    }
    let compared = joined && (any_around() || reads_any(&predicate));
    let (found, missed) = rerun_sql(&predicate, &any.target, &any.binding, &rows, false)?;
    Ok(match missed {
        None if compared => format!("({} <> 0)", exists(found)),
        None => exists(found),
        Some((misses, every)) => {
            format!("({} OR (({misses}) AND {}))", exists(found), exists(every))
        }
    })
}

/// Writes the condition of an `any`; `keyed`: MySQL can store its rows with a key.
pub fn with_key<T>(keyed: bool, write: impl FnOnce() -> T) -> T {
    let outer = KEYED.replace(keyed);
    let written = write();
    KEYED.set(outer);
    written
}

/// `joins::reruns` in the file being written.
pub fn reruns(test: &ExistsIR, semijoin: bool) -> bool {
    FACTS.with_borrow(|facts| joins::reruns(test, semijoin, &|read| facts.brought_by(read)))
}

/// Whether each test of a condition that ties two rows stands beside `or`.
fn is_beside_or(condition: &ExpressionIR) -> bool {
    let conjuncts = conjuncts(condition);
    let ties = |item: &&ExpressionIR| matches!(item, ExpressionIR::ComparisonIR(node) if column(&node.left).is_some() && column(&node.right).is_some());
    (conjuncts.iter())
        .any(|item| matches!(item, ExpressionIR::BinaryIR(node) if node.operator == "or"))
        && !conjuncts.iter().any(ties)
}

/// Whether a condition needs a test of an `Any` that a lookup finds rows by (`looked_up_by`). One beside a
/// Float is written as sums (`Ctes::zeros_apart`), which are no columns.
pub fn ties_by_any(condition: &ExpressionIR) -> bool {
    conjuncts(condition).into_iter().any(|item| match item {
        ExpressionIR::ComparisonIR(node) if node.operator == "==" => {
            beside_any(&[&node.left, &node.right]).is_some()
        }
        _ => false,
    })
}

/// Whether a condition reads a value of any type.
fn reads_any(condition: &ExpressionIR) -> bool {
    (_ir_nodes(vec![condition.clone()]).iter()).any(|node| is_builtin(node, "Any"))
}

/// Whether the condition of a subquery around the one being written, which MySQL runs again, does.
fn any_around() -> bool {
    RERUN.with_borrow(|outer| outer.as_ref().is_some_and(|outer| outer.reads_any))
}

/// The SQL of the condition of a subquery, `rerun` where MySQL runs it for each row outside, and when
/// its lookups may miss a row.
fn condition_sql(
    condition: &ExpressionIR,
    rerun: Option<Rerun>,
) -> SqlResultOf<(String, Vec<String>)> {
    let place = PLACE.replace(Place::Key(Kept::True));
    let standing = STANDING.replace(Some(Standing::TOP));
    let outer = RERUN.replace(rerun);
    let sql = _render_mysql_expression(condition, false);
    let misses = (RERUN.replace(outer)).map_or_else(Vec::new, |rerun| rerun.misses);
    PLACE.set(place);
    STANDING.set(standing);
    Ok((sql?, misses))
}

/// The SQL of the condition of a subquery over `rows`, those of `target` named `binding`, that MySQL
/// runs for each row outside; where its lookups may miss a row, also when, and the condition of the
/// second subquery.
fn rerun_sql(
    condition: &ExpressionIR,
    target: &SymbolId,
    binding: &str,
    rows: &str,
    ordered: bool,
) -> SqlResultOf<(String, Option<(String, String)>)> {
    let second = RERUN.with_borrow(|outer| outer.as_ref().is_some_and(|outer| outer.second));
    let reads_any = any_around() || reads_any(condition);
    let reads = FACTS.with_borrow(|facts| facts.reads.get(target).copied());
    let written = |second: bool| {
        let rerun = Rerun {
            binding: Some(binding.to_owned()),
            rows: rows.to_owned(),
            second,
            repeats: !second && reads.is_none_or(|reads| reads <= MOST_READS),
            ordered,
            reads_any,
            misses: Vec::new(),
        };
        condition_sql(condition, Some(rerun))
    };
    let (found, misses) = written(second)?;
    if misses.is_empty() {
        return Ok((found, None));
    }
    let (every, _) = written(true)?;
    Ok((found, Some((misses.join(" OR "), every))))
}

/// The subquery that finds the last of `rows`, those of `target` named `binding`, for each row
/// outside (`JoinTarget::search`).
pub fn last_row_sql(
    condition: &ExpressionIR,
    target: &SymbolId,
    binding: &str,
    rows: &str,
    subquery: &dyn Fn(&str) -> String,
) -> SqlResultOf<String> {
    let (found, missed) = rerun_sql(condition, target, binding, rows, true)?;
    let found = subquery(&found);
    Ok(match missed {
        None => found,
        Some((misses, every)) => {
            format!(
                "CASE WHEN {misses} THEN {} ELSE {found} END",
                subquery(&every)
            )
        }
    })
}

fn bound_can_fail(value: &ExpressionIR) -> bool {
    FACTS.with_borrow(|facts| range_failure(value, &facts.failing))
}

fn upper_can_be_skipped(range: &BetweenIR) -> bool {
    !matches!(literal_value(&range.lower), Some(StaticValue::None)) && bound_can_fail(&range.upper)
}

fn lower_must_run(range: &BetweenIR) -> bool {
    range.value.value_type().nullability != NullabilityIR::NonNull && bound_can_fail(&range.lower)
}

/// MySQL can allocate a hidden temporary column per occurrence of a group
/// expression, even for the key beside an aggregate. Also keep a read single
/// and avoid doubling a growing nest of ranges.
fn can_pair(range: &BetweenIR) -> bool {
    let mut nested = false;
    for (i, side) in [&range.value, &range.lower, &range.upper]
        .into_iter()
        .enumerate()
    {
        if matches!(number_literal(side), Some(StaticValue::Decimal(_)))
            && side
                .value_type()
                .digits
                .0
                .is_some_and(|digits| !comparison_scale(digits))
        {
            // One comparison may need a CAST that BETWEEN did not need.
            return false;
        }
        for node in source_order(vec![side.clone()]) {
            if matches!(node, ExpressionIR::AggregateCallIR(_)) || is_window(&node) {
                return false;
            }
            if i == 0 {
                match node {
                    ExpressionIR::ExistsIR(_) => return false,
                    ExpressionIR::BetweenIR(_) if nested => return false,
                    ExpressionIR::BetweenIR(_) => nested = true,
                    _ => {}
                }
            }
        }
    }
    true
}

fn comparison_scale(digits: DecimalType) -> bool {
    digits.scale <= 30
}

/// MySQL reads both bounds of BETWEEN even when the lower comparison is false, and
/// neither for a NULL middle. An aggregate argument runs before either comparison.
fn range_failure(value: &ExpressionIR, failing: &Constants) -> bool {
    match value {
        // This includes the canonical zero that protects an ordered Float key.
        ExpressionIR::BinaryIR(op) if op.operator == "+" && int_literal(&op.right) == Some(0) => {
            range_failure(&op.left, failing)
        }
        ExpressionIR::BinaryIR(op)
            if matches!(op.operator.as_str(), "+" | "-" | "*")
                && let (Some(x), Some(y)) = (int_literal(&op.left), int_literal(&op.right)) =>
        {
            let result = match op.operator.as_str() {
                "+" => x.checked_add(y),
                "-" => x.checked_sub(y),
                _ => x.checked_mul(y),
            };
            result.is_none_or(|n| i64::try_from(n).is_err())
        }
        ExpressionIR::AggregateCallIR(_) => false,
        ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => is_output_of(value, failing),
        _ => {
            fails_itself(value)
                || value
                    .nested_expressions()
                    .into_iter()
                    .any(|part| range_failure(part, failing))
        }
    }
}

/// Whether the SQL of a range is a test for each bound: MySQL compares the three values of a
/// BETWEEN as one type, and here each pair has its own, such as a text between a `Text` and the
/// `UUID` that it spells. A BETWEEN reads a JSON value, which an `Any`
/// can store too, as a number or a text; an `Any` that nests an `any` stands once between two Floats,
/// beside which it is a number. Two bounds that may be one number near zero have the CAST of `tested`, and MySQL
/// rounds the CASTs of a BETWEEN to the key of a BIGINT.
pub fn is_split(range: &BetweenIR) -> bool {
    let (value, lower, upper) = (&range.value, &range.lower, &range.upper);
    let one_number = match (near_zero(lower), near_zero(upper)) {
        (Some(lower), Some(upper)) => lower == upper,
        _ => is_cut(lower) && is_cut(upper),
    };
    if one_number && !is_literal(value) {
        return true;
    }
    // MySQL can turn two spellings of one expression into an equality, even for a product
    // such as 2.5 * SIGN(1) beside 2.50 * SIGN(1). Keep both bounds with their own digits.
    // server fault: rounded-index-key
    let plain = |part: &ExpressionIR| _runtime_semantic_value(&part.rewrite(&mut drop_plus));
    if may_be_integer_column(value.value_type())
        && !is_literal(value)
        && [lower, upper]
            .iter()
            .all(|bound| is_builtin(bound, "Decimal") && !holds(value, bound))
        && !written_alike(lower, upper)
        && plain(lower) == plain(upper)
    {
        return true;
    }
    if equals_bound(range) {
        return false;
    }
    let of = |name| {
        [value, lower, upper]
            .iter()
            .any(|item| is_builtin(item, name))
    };
    if of("Json") {
        return true;
    }
    if of("Any") {
        let floats = [lower, upper].map(|bound| compared(bound) == Some(Operand::Double));
        return !nests_any(&[value]) || floats != [true; 2];
    }
    // A shared label can have a different place in each declaration.
    if is_enum(lower)
        && is_enum(upper)
        && lower.value_type().canonical_name != upper.value_type().canonical_name
    {
        return true;
    }
    // A Decimal between two Floats is compared as one, and so are its bounds beside a Float.
    let exact = decimals::two_tests(range);
    let double = |operand: &ExpressionIR| {
        compared(operand) == Some(Operand::Double)
            || !exact && decimals::compares_as_float(operand, &[value, lower, upper])
    };
    let written = |bound: &ExpressionIR| matches!(literal_value(bound), Some(StaticValue::Str(_)));
    let spelled = |bound: &ExpressionIR| is_civil(bound) || is_enum(bound);
    !double(value) && double(lower) != double(upper)
        || !written(lower)
            && !written(upper)
            && (typed_time(value, lower) != typed_time(value, upper)
                || is_text(lower) && spelled(upper)
                || spelled(lower) && is_text(upper))
}

/// Whether the SQL of a range is `=`: an `Any` is one of its values, and its bounds are written
/// alike.
pub fn equals_bound(range: &BetweenIR) -> bool {
    let BetweenIR {
        value,
        lower,
        upper,
        ..
    } = range;
    [value, lower, upper]
        .iter()
        .any(|item| is_builtin(item, "Any"))
        && written_alike(lower, upper)
}

/// Whether two expressions are one, down to the digits of each Decimal: `==` takes two of one binary64
/// for one, such as 1.0 and 1.00, and ignores the digits of a type.
pub(super) fn written_alike(left: &ExpressionIR, right: &ExpressionIR) -> bool {
    let digits = |side: &ExpressionIR| {
        source_order(vec![side.clone()]).map(|node| {
            let written = match number_literal(&node) {
                Some(StaticValue::Decimal(value)) => Some(value.clone()),
                _ => None,
            };
            (node.value_type().digits.0, written)
        })
    };
    _runtime_semantic_value(left) == _runtime_semantic_value(right)
        && digits(left).eq(digits(right))
}

/// The one writing of a Text literal in the statement being written.
fn text_literal(text: &str) -> SqlResultOf<String> {
    let number = FACTS.with_borrow(|facts| {
        let apart =
            facts.texts.apart() && matches!(TEXT_PLACE.get(), TextPlace::Apart | TextPlace::Other);
        apart.then(|| facts.texts.number(text))
    });
    match number {
        Some(number) => apart_text_literal(text, number),
        None => _render_text_literal(text),
    }
}

/// Refuses a Text literal beside a `Json` value: PostgreSQL reads it as JSON, and MySQL as the text
/// of a JSON string, which no object, array or number equals.
fn json_beside_text(operands: &[&ExpressionIR]) -> SqlResultOf<()> {
    let any = |name| operands.iter().any(|operand| is_builtin(operand, name));
    if any("Json") && any("Text") {
        return Err(mysql_error(
            "MySQL compares a Json value with a quoted text as a JSON string, so \"{}\" equals no \
             object; compare it with another Json value",
        ));
    }
    Ok(())
}

/// The test `test` of the first two `operands`, which `write` places in it, in the form that their
/// two MySQL types need; `collates` says which of them take a collation.
pub(crate) fn tested(
    test: &str,
    operands: &[&ExpressionIR],
    write: impl Fn(&[String]) -> String,
) -> SqlResultOf<String> {
    let mut bounds = String::new();
    let mut sql = tested_with_bounds(&mut bounds, test, operands, write)?;
    sql.push_str(&bounds);
    Ok(sql)
}

fn tested_with_bounds(
    bounds: &mut String,
    test: &str,
    operands: &[&ExpressionIR],
    write: impl Fn(&[String]) -> String,
) -> SqlResultOf<String> {
    json_beside_text(operands)?;
    let place = PLACE.replace(Place::Compared);
    let time = operands.iter().find(|operand| is_time(operand));
    let operands: Vec<_> = (operands.iter())
        .map(|operand| {
            (time.and_then(|time| typed_time(operand, time)))
                .map_or(Cow::Borrowed(*operand), Cow::Owned)
        })
        .collect();
    let operands: &[&ExpressionIR] = &(operands.iter().map(AsRef::as_ref)).collect::<Vec<_>>();
    let sql = (operands.iter())
        .map(|operand| _render_mysql_expression(operand, true))
        .collect::<SqlResultOf<Vec<_>>>();
    PLACE.set(place);
    let mut sql = sql?;
    if matches!(test, "<" | "<=" | ">" | ">=" | "between")
        && let Some(of) = operands.iter().find(|operand| is_enum(operand))
    {
        for (operand, sql) in operands.iter().zip(&mut sql) {
            *sql = match operand {
                ExpressionIR::LiteralIR(label) => enum_label_place(of, &label.value)?,
                _ => enum_place(of, sql)?,
            };
        }
        return Ok(write(&sql));
    }
    if operands.iter().any(|operand| is_builtin(operand, "UUID")) {
        for (operand, sql) in operands.iter().zip(&mut sql) {
            if let Some(StaticValue::Str(text)) = literal_value(operand)
                && constants::uuid(text).is_some()
            {
                // A UUID is a BINARY(16), which no text of one equals.
                *sql = format!("UUID_TO_BIN('{text}', 0)");
            }
        }
    }
    // In a mixed or row-dependent list MySQL compares integers by their bits, so -1 can
    // match the largest BIGINT UNSIGNED. A small nonnegative literal has the same value either way.
    // server fault: opposite-signs-in-a-list
    if test == "in"
        && may_be_integer_column(operands[0].value_type())
        && operands[1..]
            .iter()
            .any(|option| is_builtin(option, "Decimal") || !is_literal(option))
        && operands
            .iter()
            .any(|operand| is_builtin(operand, "Decimal"))
    {
        for (option, written) in operands[1..].iter().zip(&mut sql[1..]) {
            if may_be_integer_column(option.value_type())
                && !int_literal(option).is_some_and(|n| (0..=i128::from(i64::MAX)).contains(&n))
            {
                *written = format!("({written}{AS_DECIMAL})");
            }
        }
    }
    let any = operands.iter().any(|operand| is_builtin(operand, "Any"));
    // MySQL reads two equal bounds as `=`, but for a JSON value.
    let alike = test == "between" && sql[1] == sql[2];
    let test = if alike { "==" } else { test };
    let write = |sql: &[String]| {
        if alike && any {
            format!("{} = {}", sql[0], sql[1])
        } else {
            write(sql)
        }
    };
    let Collates { at, bare, shared } = text_collates(test, operands, place);
    if !bare.is_empty() {
        let length: usize = sql.iter().map(String::len).sum();
        render::fits((1 + bare.len()) * length, over_limit)?;
        let mut tests = vec![write(&collated(&sql, &at))];
        if shared {
            tests.push(write(&sql));
            return Ok(tests.join(" AND "));
        }
        for side in bare {
            let other = &sql[1 - side];
            if matches!(test, "<" | "<=" | ">" | ">=") {
                // CHAR strips spaces from a bound and from an indexed prefix of a row. Raise
                // spaces in the upper lookup. For the lower one, keep only a prefix whose bytes
                // exceed space, up to the maximum CHAR length. Always check the actual endpoints.
                // server fault: char-key-without-its-end
                let bound = if test.starts_with('<') == (side == 0) {
                    format!("<= REPLACE({other}, ' ', '!')")
                } else {
                    format!(">= REGEXP_SUBSTR(LEFT({other}, 255), '^[^[:cntrl:] ]*')")
                };
                bounds.push_str(&format!(" AND {} {bound}{BINARY_COLLATE}", sql[side]));
                render::fits(bounds.len(), over_limit)?;
            } else {
                let mut sides = vec![format!("UNHEX(HEX({other}))"); sql.len()];
                sides[0].clone_from(&sql[side]);
                tests.push(write(&sides));
            }
        }
        return Ok(tests.join(" AND "));
    }
    sql = collated(&sql, &at);
    let form = (operands[1..].iter())
        .map(|beside| pair(test, operands[0], beside))
        .find(|form| *form != PairTest::Plain);
    // A comparison that is compared itself: MySQL answers one of a column and a bare number that the
    // column's type does not have, such as `age = 0.5`, before it runs, and a semijoin then takes
    // the NULL of a NULL column for FALSE.
    // server fault: number-tested-before-the-row
    let within = place == Place::Compared && form != Some(PairTest::Double);
    // MySQL cuts a number near zero beside each column that may be a DECIMAL: a file may declare one
    // as Int or as Float too, and the SUM of a BIGINT is one.
    let mut near = vec![false; operands.len()];
    if within || !matches!(test, "in" | "between") {
        for (at, operand) in operands.iter().enumerate() {
            let mut others = operands.iter().enumerate();
            near[at] = form != Some(PairTest::Double)
                && is_cut(operand)
                && others.any(|(other, side)| other != at && !is_literal(side));
            let sql = &mut sql[at];
            match (number_literal(operand), operand.value_type().digits.0) {
                (Some(StaticValue::Decimal(_)), Some(digits)) if within || near[at] => {
                    if !comparison_scale(digits) {
                        return Err(mysql_error(format!(
                            "MySQL holds at most 30 decimal places: a number of this comparison has {}",
                            digits.scale
                        )));
                    }
                    *sql = decimal_cast(sql, digits);
                }
                (Some(StaticValue::Float(_)), _) if near[at] => {
                    *sql = format!("CAST({sql} AS DOUBLE)");
                }
                // As in `argument`, a sum shows MySQL a NULL of the row that an outer JOIN lacks.
                _ if near[at] && holds_outer_join() => *sql = format!("({sql} + 0)"),
                _ if near[at] => *sql = format!("COALESCE({sql})"),
                _ => {}
            }
        }
        // `<=>` passes on the value of any constant.
        if test == "same_value" {
            for (at, operand) in operands.iter().enumerate() {
                if near[1 - at] && !near[at] && column(without_plus(operand)).is_some() {
                    sql[at] = format!("COALESCE({})", sql[at]);
                }
            }
        }
    }
    let cast = |target: &str, needed: &dyn Fn(&ExpressionIR) -> bool| {
        let operands: Vec<_> = (operands.iter().zip(&sql))
            .map(|(operand, sql)| {
                let number = is_builtin(operand, "Decimal");
                if (number || !is_literal(operand)) && needed(operand) {
                    format!("CAST({sql} AS {target})")
                } else {
                    sql.clone()
                }
            })
            .collect();
        write(&operands)
    };
    // Each copy of an `any` holds its tests again, so one that nests another stands once.
    let key = matches!(place, Place::Key(_) | Place::Or);
    let either = place == Place::Or && test != "!=";
    let once = key && nests_any(operands);
    // A Float that equals such a number passes it on, and by a CAST MySQL reads the key of a BIGINT
    // wrong. Two bounds do neither.
    let range = key && matches!(test, "==" | "!=") && near.contains(&true) && are_doubles(operands);
    // The two constants that `Standing` tells of. MySQL puts none into an argument.
    // server fault: constants-compared-by-the-collation-of-a-column
    let constants = key
        && STANDING.get().is_some_and(Standing::in_arm)
        && matches!(test, "==" | "!=" | "same_value")
        && operands
            .iter()
            .any(|side| is_literal(side) && holds_alike(side));
    // The copies of the operands that the forms below write.
    let copies = match form {
        _ if once => 1,
        _ if constants => 2,
        _ if range => 3,
        Some(PairTest::Bounds) if key => 3 - usize::from(test == "!="),
        Some(PairTest::Again) if either => 8 + 2 * usize::from(test == "same_value"),
        Some(PairTest::Again) if key && test == "==" => 4,
        Some(PairTest::Again | PairTest::Stamps) if key => 2 - usize::from(test == "!="),
        _ => 1,
    };
    render::fits(
        copies * sql.iter().map(String::len).sum::<usize>(),
        over_limit,
    )?;
    let outer = holds_outer_join();
    Ok(match form {
        _ if constants => {
            let whole = write(&sql);
            if once {
                argument(&whole, outer)
            } else {
                again(test, &whole, &whole, outer)
            }
        }
        None if range => {
            let (low, joined, high, equal) = match test {
                "==" => ("<=", "AND", ">=", "="),
                _ => ("<", "OR", ">", "<>"),
            };
            let bounds = format!("{0} {low} {1} {joined} {0} {high} {1}", sql[0], sql[1]);
            if operands.iter().any(|operand| is_literal(operand)) {
                bounds
            } else {
                // MySQL hashes no bounds, and a column that reads a field in a null test has two
                // values. No side is a column in the test of a hash.
                let side = |at: usize| match near[at] {
                    true => sql[at].clone(),
                    false => format!("({} + 0)", sql[at]),
                };
                format!("{bounds} {joined} {} {equal} {}", side(0), side(1))
            }
        }
        // MySQL also puts a constant that a Float equals into a test that reads no key.
        Some(form) if !key && form != PairTest::Double => write(&sql),
        None | Some(PairTest::Plain) => write(&sql),
        Some(PairTest::Bounds | PairTest::Again | PairTest::Stamps) if once => {
            argument(&write(&sql), outer)
        }
        Some(PairTest::Bounds) => bounded(test, &write(&sql), &sql[0], &sql[1]),
        Some(PairTest::Again) => {
            let whole = write(&sql);
            let beside_key = || {
                let beside = beside_any(&operands[..2])?;
                let any = usize::from(!is_builtin(operands[0], "Any"));
                let number = matches!(beside, Operand::Int | Operand::Decimal(_));
                let in_order = number && FACTS.with_borrow(|facts| facts.reads_in_order);
                let mut first = keyless([&sql[0], &sql[1]], any, beside, in_order, write);
                if either
                    && column(operands[1 - any]).is_some()
                    && let Some(own) = by_own_key(test, beside, &sql[1 - any], &sql[any])
                {
                    first = format!("{first} AND {own}");
                }
                if !in_order || column(operands[any]).is_none() {
                    return Some(first);
                }
                // The key still serves between two bounds. A number is no column in them, whose own key
                // would miss an exact one that is another DOUBLE.
                let (key, value) = (&sql[any], format!("COALESCE({})", sql[1 - any]));
                let bounds = format!("{key} <= {value} AND {key} >= {value}");
                Some(match test {
                    "==" => format!("{bounds} AND {first}"),
                    "same_value" if either => {
                        format!("({bounds} OR {key} <=> {value}) AND {first}")
                    }
                    _ => first,
                })
            };
            let first = looked_up(&operands[..2], &sql).map(|sides| write(&sides));
            match first.or_else(beside_key) {
                Some(first) => again(test, &first, &whole, outer),
                // MySQL knows the value of such a column, and converts that to the type of the key.
                None if !operands.iter().any(|side| is_one_column(side)) => {
                    again(test, &whole, &whole, outer)
                }
                None if test == "==" => {
                    let first = format!("{0} <= {1} AND {0} >= {1}", sql[0], sql[1]);
                    again(test, &first, &whole, outer)
                }
                None => argument(&whole, outer),
            }
        }
        Some(PairTest::Stamps) => {
            let day = |operand: &ExpressionIR| is_builtin(operand, "Date");
            let days = operands.iter().any(|operand| day(operand));
            let second = cast("DATETIME(6)", &|operand| day(operand) || !days);
            if test == "!=" {
                second
            } else {
                format!("{} AND {second}", write(&sql))
            }
        }
        Some(PairTest::Double) => cast("DOUBLE", &|operand| {
            compared(operand) != Some(Operand::Double)
        }),
    })
}

/// The sides of a test of an `Any` that MySQL answers by a lookup which misses no row: in the condition
/// of a subquery that MySQL runs again for each row outside it, that of a column of its rows by a value
/// of the row.
fn looked_up(sides: &[&ExpressionIR], sql: &[String]) -> Option<Vec<String>> {
    let own = |side: &ExpressionIR| {
        let binding = match side {
            ExpressionIR::AnyFieldIR(read) => &*read.binding,
            ExpressionIR::FieldRefIR(read) => match &*read.qualifier {
                [qualifier] => qualifier,
                _ => return false,
            },
            _ => return false,
        };
        RERUN.with_borrow(|rerun| {
            let rerun = rerun.as_ref();
            rerun.is_some_and(|rerun| rerun.binding.as_deref() == Some(binding))
        })
    };
    if PLACE.get() != Place::Key(Kept::True) {
        return None;
    }
    let key = (0..2).find(|key| {
        let (side, value) = (without_plus(sides[*key]), sides[1 - key]);
        let outside = || !_ir_nodes(vec![value.clone()]).iter().any(own);
        own(side) && !is_one_column(side) && outside()
    })?;
    let (side, value) = (sides[key], sides[1 - key]);
    if is_literal(value) {
        return None;
    }
    let (types, values) = ([side, value].map(compared), [&*sql[key], &*sql[1 - key]]);
    let value = RERUN.with_borrow_mut(|rerun| {
        let rerun = rerun.as_mut()?;
        let types = [types[0]?, types[1]?];
        let (value, misses) = looked_up_by(types, values, &rerun.rows, rerun.ordered)?;
        if !misses.is_empty() && !rerun.repeats {
            return None;
        }
        for miss in misses {
            if !rerun.misses.contains(&miss) {
                rerun.misses.push(miss);
            }
        }
        Some(value)
    })?;
    let mut sides = sql.to_vec();
    sides[1 - key] = value;
    Some(sides)
}

/// Whether an expression reads no field, and is no bare literal.
fn is_field_free(expression: &ExpressionIR) -> bool {
    is_computed_once(expression, &|_| false)
}

/// Whether the fields that an expression reads have one value in all rows, which MySQL knows
/// (`Facts::fixed`).
fn is_one_column(expression: &ExpressionIR) -> bool {
    let fixed = |read: &_| FACTS.with_borrow(|facts| is_output_of(read, &facts.fixed));
    !is_literal(expression) && !is_field_free(expression) && is_computed_once(expression, &fixed)
}

/// What an `Any` is compared with where one of the two is a column that MySQL may look up by the
/// other; None beside a literal and a number that is computed without a field, whose lookup misses
/// no row, and beside a value of columns that have one value in all rows.
pub fn beside_any(sides: &[&ExpressionIR]) -> Option<Operand> {
    let constant = |side: &&ExpressionIR| {
        let number = matches!(compared(side), Some(Operand::Int | Operand::Decimal(_)));
        is_literal(side) || is_one_column(side) || number && is_field_free(side)
    };
    let of: Vec<Operand> = (sides.iter().map(|side| compared(side))).collect::<Option<_>>()?;
    if !of.contains(&Operand::Any)
        || !sides.iter().any(|side| column(side).is_some())
        || sides.iter().any(constant)
    {
        return None;
    }
    of.into_iter()
        .rfind(|side| *side != Operand::Any)
        .or(Some(Operand::Any))
}

/// How the test `test` of two expressions is written.
pub(super) fn pair(test: &str, left: &ExpressionIR, right: &ExpressionIR) -> PairTest {
    let (operand, beside) = if is_literal(left) {
        (right, left)
    } else {
        (left, right)
    };
    let one_column = column(operand).is_some() && column(operand) == column(beside);
    if one_column || is_literal(operand) || holds(operand, beside) {
        return PairTest::Plain;
    }
    match (compared(operand), compared(beside)) {
        (Some(operand), Some(beside)) => pair_test(test, operand, beside),
        _ => PairTest::Plain,
    }
}

/// Whether the type of `operand` has the value of a literal, or MySQL compares both exactly.
pub(super) fn holds(operand: &ExpressionIR, literal: &ExpressionIR) -> bool {
    let any = is_builtin(operand, "Any");
    if let Some(value) = number_literal(literal) {
        return match value {
            StaticValue::Decimal(value) => {
                is_whole(value) || !any && !may_be_integer_column(operand.value_type())
            }
            _ => false,
        };
    }
    match literal_value(literal) {
        // A number or a time in a text, such as `1.5` or `2024-01-31 10:00:00`: more than the
        // digits of an Int or a Date.
        Some(StaticValue::Str(text)) if any => {
            let digits = |c: char| c.is_ascii_digit() || c == '-';
            !text.starts_with(|c| digits(c) || matches!(c, ' ' | '+' | '.'))
                || text.chars().all(digits)
        }
        // A Date and a Timestamp of any digits have it without a fraction, and a Text has each one.
        Some(StaticValue::Str(text)) => is_builtin(operand, "Text") || !text.contains('.'),
        Some(StaticValue::DateTime(at)) => {
            at.microsecond == 0
                && (["Timestamp", "Instant"]
                    .iter()
                    .any(|name| is_builtin(operand, name))
                    || (at.hour, at.minute, at.second) == (0, 0, 0))
        }
        value => value.is_some(),
    }
}

/// A file can declare an integer column as Int, Decimal(p, 0) or a bare Decimal.
pub(super) fn may_be_integer_column(of: &TypeRefIR) -> bool {
    of.canonical_kind == TypeKindIR::Builtin
        && match of.canonical_name.as_str() {
            "Int" => true,
            "Decimal" => of.digits.0.is_none_or(|digits| digits.scale == 0),
            _ => false,
        }
}

/// Whether a number has no digit but 0 after the point.
pub(super) fn is_whole(number: &pyvalue::decimal::PyDecimal) -> bool {
    let text = number.format_f();
    (text.split_once('.')).is_none_or(|(_, places)| places.bytes().all(|digit| digit == b'0'))
}

/// What MySQL compares an expression as, where it may go wrong.
fn compared(expression: &ExpressionIR) -> Option<Operand> {
    if number_literal(expression).is_none() && literal_value(expression).is_some() {
        return Some(Operand::Timestamp);
    }
    Some(match _builtin_type_name(expression)? {
        "Any" => Operand::Any,
        "Int" | "Duration" => Operand::Int,
        "Decimal" => decimal(expression),
        "Float" => Operand::Double,
        "Date" => Operand::Date,
        "Timestamp" | "Instant" => Operand::Timestamp,
        "Text" | "Bytes" | "UUID" => Operand::Text,
        _ => return None,
    })
}

/// What MySQL compares a Decimal as: a computed one has its own digits, and a column those that it
/// is held with.
fn decimal(expression: &ExpressionIR) -> Operand {
    // A column with the digits of a `cast_type` has more than its type.
    let holds = |(precision, scale)| {
        !computes_ints()
            || digits_written(expression).is_ok_and(|(most, at, _)| most - at <= precision - scale)
    };
    match decimals::exact(expression) {
        Some(Operand::Decimal(Some(digits))) if holds(digits) => Operand::Decimal(Some(digits)),
        _ => held_number(expression).unwrap_or(Operand::Decimal(None)),
    }
}

/// What MySQL compares a Decimal column as, where its type alone does not say it.
fn held_number(expression: &ExpressionIR) -> Option<Operand> {
    held(expression, |facts| &facts.numbers)
}

/// The digits of a column, where `hold_numbers` holds them.
pub(crate) fn held_digits(expression: &ExpressionIR) -> Option<Counted> {
    held(expression, |facts| &facts.digits)
}

fn held<T: Copy>(
    expression: &ExpressionIR,
    of: impl Fn(&Facts) -> &HashMap<(String, String), T>,
) -> Option<T> {
    let (owner, name) = column(expression)?;
    FACTS.with_borrow(|facts| {
        let owner = owner.map_or(&facts.reader, |owner| &owner.name);
        of(facts).get(&(owner.clone(), name.to_owned())).copied()
    })
}

fn computes_ints() -> bool {
    FACTS.with_borrow(|facts| facts.computes_ints)
}

/// Whether MySQL may compute an Int as a DECIMAL that passes 64 bits (`WideInts`).
fn computes_int(expression: &ExpressionIR) -> bool {
    decimals::summand(expression).is_some()
        || matches!(expression, ExpressionIR::BinaryIR(node)
            if matches!(node.operator.as_str(), "+" | "-" | "*"))
}

/// The name of a column and the relation that owns it, None for the one being written.
pub fn column(expression: &ExpressionIR) -> Option<(Option<&SymbolId>, &str)> {
    match expression {
        ExpressionIR::FieldRefIR(read) => Some(match &read.field {
            Some(field) => (Some(field.owner.as_deref()?), &field.name),
            None => (None, &read.name),
        }),
        ExpressionIR::AnyFieldIR(read) => Some((Some(&read.relation), &read.name)),
        _ => None,
    }
}

pub(super) fn is_literal(expression: &ExpressionIR) -> bool {
    literal_value(expression).is_some() || number_literal(expression).is_some()
}

/// The value of a literal, of an Int without its sign.
fn literal_value(expression: &ExpressionIR) -> Option<&StaticValue> {
    match expression {
        ExpressionIR::LiteralIR(literal) => Some(&literal.value),
        ExpressionIR::UnaryIR(unary) if is_builtin(&unary.operand, "Int") => {
            literal_value(&unary.operand)
        }
        _ => None,
    }
}

/// A value without the unary plus before it, which MySQL leaves out.
pub fn without_plus(value: &ExpressionIR) -> &ExpressionIR {
    match value {
        ExpressionIR::UnaryIR(node) if node.operator == "+" => without_plus(&node.operand),
        _ => value,
    }
}

/// A rewrite that drops a unary plus anywhere in the expression, as MySQL does.
pub(super) fn drop_plus(value: &ExpressionIR) -> Option<ExpressionIR> {
    let inner = without_plus(value);
    (!std::ptr::eq(inner, value)).then(|| inner.rewrite(&mut drop_plus))
}

/// Whether a side is a column that has one value in all rows, which MySQL reads as that value.
fn is_single(side: &ExpressionIR) -> bool {
    let side = without_plus(side);
    FACTS.with_borrow(|facts| {
        is_output_of(side, &facts.constants) || is_output_of(side, &facts.late)
    })
}

/// Whether MySQL may cut a side to 0: a number near zero, or a column that has one value in all rows,
/// but not where that is a number that MySQL does not cut.
fn is_cut(side: &ExpressionIR) -> bool {
    let places = match compared(side) {
        Some(Operand::Decimal(digits)) => digits.is_none_or(|(_, places)| places > 0),
        kind => kind == Some(Operand::Double),
    };
    let uncut = || FACTS.with_borrow(|facts| is_output_of(without_plus(side), &facts.uncut));
    is_near_zero(side) || places && is_single(side) && !uncut()
}

fn are_doubles(sides: &[&ExpressionIR]) -> bool {
    (sides.iter()).all(|side| compared(side) == Some(Operand::Double))
}

/// Whether the SQL of `==` between two values is a test for each bound: a Float and a number near zero.
pub fn is_two_bounds(sides: &[&ExpressionIR]) -> bool {
    are_doubles(sides) && sides.iter().any(|side| is_near_zero(side))
}

/// Whether MySQL cuts a number to 0 (`mysql_pairs::is_cut_to_zero`), and so it does with a
/// column that has one value in all rows. It passes the value of an equality on to the other tests of
/// the column, so no such test holds a bare one.
pub(super) fn is_near_zero(literal: &ExpressionIR) -> bool {
    near_zero(literal).is_some()
}

/// The digits of such a number.
fn near_zero(literal: &ExpressionIR) -> Option<String> {
    fn text(literal: &ExpressionIR) -> Option<String> {
        match literal {
            ExpressionIR::LiteralIR(literal) => match &literal.value {
                StaticValue::Decimal(value) => Some(value.format_f()),
                StaticValue::Float(value) => Some(value.to_string()),
                _ => None,
            },
            ExpressionIR::UnaryIR(unary) if unary.operator == "+" => text(&unary.operand),
            ExpressionIR::UnaryIR(unary) if unary.operator == "-" => {
                let operand = text(&unary.operand)?;
                Some(
                    (operand.strip_prefix('-').map(str::to_owned)).unwrap_or(format!("-{operand}")),
                )
            }
            _ => None,
        }
    }
    text(literal)
        .filter(|text| is_cut_to_zero(text))
        .map(|text| text.trim_end_matches('0').to_owned())
}

/// The value of a Decimal or a Float literal, without its sign.
pub(super) fn number_literal(expression: &ExpressionIR) -> Option<&StaticValue> {
    match expression {
        ExpressionIR::LiteralIR(literal) => Some(&literal.value)
            .filter(|value| matches!(value, StaticValue::Float(_) | StaticValue::Decimal(_))),
        ExpressionIR::UnaryIR(unary) if matches!(&*unary.operator, "+" | "-") => {
            number_literal(&unary.operand)
        }
        _ => None,
    }
}

/// Whether an Int `/` or `%` needs a guard: MySQL gives NULL for a zero divisor. A literal divisor
/// shows that it is not 0, nor, for `/`, 1.
fn divides_guarded(expression: &ExpressionIR) -> bool {
    let ExpressionIR::BinaryIR(binary) = expression else {
        return false;
    };
    let least = match binary.operator.as_str() {
        "/" => 2,
        "%" => 1,
        _ => return false,
    };
    is_builtin(expression, "Int")
        && !_signed_int_literal(&binary.right).is_some_and(|value| value < 0 || value >= least)
}

/// The operator of a value for a row that no reader shows (`unshown`).
pub const NOT_SHOWN: &str = "not_shown";

/// Columns by the relation that owns them, each with the name of the one that takes its place.
pub type Unshown = HashMap<(Arc<SymbolId>, String), String>;

/// The operator of an output that its type may not hold (`test_outputs`).
pub const TESTED: &str = "tested";

thread_local! {
    /// Whether SQL repeats an operand, whose own operations then stand without their guards.
    static REPEATING: Cell<bool> = const { Cell::new(false) };
    /// Whether an expression under `NOT_SHOWN` is being written.
    static UNSHOWN: Cell<bool> = const { Cell::new(false) };
}

/// Holds `Facts::unshown` for the statement being written.
pub fn hold_unshown(columns: Unshown) {
    FACTS.with_borrow_mut(|facts| facts.unshown = columns);
}

/// The name by which the value being written reads a column. The expression keeps the column's own,
/// by which everything else finds its type and its digits.
fn read_name(expression: &ExpressionIR, name: &str) -> String {
    let owner = match expression {
        ExpressionIR::FieldRefIR(read) => read.field.as_ref().and_then(|field| field.owner.clone()),
        ExpressionIR::AnyFieldIR(read) => Some(read.relation.clone()),
        _ => None,
    };
    let owner = owner.filter(|_| UNSHOWN.get());
    let found = owner.and_then(|owner| {
        FACTS.with_borrow(|facts| facts.unshown.get(&(owner, name.to_owned())).cloned())
    });
    found.unwrap_or_else(|| name.to_owned())
}

/// `render` for the later copies of an operand that the SQL computes with its guards first.
fn repeated<T>(render: impl FnOnce() -> T) -> T {
    let outer = REPEATING.replace(true);
    let sql = render();
    REPEATING.set(outer);
    sql
}

/// A branch of a conditional, without guards where it is one of the values that the test has
/// `computed`: the same SQL over the same row.
fn branch_sql(
    branch: &ExpressionIR,
    computed: &[&ExpressionIR],
    integer: bool,
) -> SqlResultOf<String> {
    let kind = std::mem::discriminant(branch);
    let bare = |value: &ExpressionIR| repeated(|| render_operand(value, true, integer));
    for value in computed {
        if !REPEATING.get()
            && std::mem::discriminant(*value) == kind
            && dropped(|| Ok(bare(value)? == bare(branch)?))?
        {
            return bare(branch);
        }
    }
    render_operand(branch, true, integer)
}

/// Whether a Float `*` needs a guard: MySQL's DOUBLE product of values that are not zero may round
/// to 0, where PostgreSQL's fails. A factor that is written as a number of 1 or more cannot do so.
fn multiplies_guarded(expression: &ExpressionIR) -> bool {
    let ExpressionIR::BinaryIR(binary) = expression else {
        return false;
    };
    let scales = |factor: &ExpressionIR| {
        matches!(factor, ExpressionIR::LiteralIR(_))
            && _render_mysql_expression(factor, true)
                .is_ok_and(|sql| sql.parse::<f64>().is_ok_and(|value| value >= 1.0))
    };
    binary.operator == "*"
        && is_builtin(expression, "Float")
        && !scales(&binary.left)
        && !scales(&binary.right)
}

/// Whether MySQL can fail to compute the expression from its operands: by a failure of Pietto's
/// (`raises_itself`), or by a number outside its type.
pub fn fails_itself(expression: &ExpressionIR) -> bool {
    let number = |name| is_builtin(expression, name);
    raises_itself(expression)
        || match expression {
            ExpressionIR::BinaryIR(binary) => match binary.operator.as_str() {
                // The least Int has no quotient by -1.
                "/" if number("Int") => _signed_int_literal(&binary.right) == Some(-1),
                "+" | "-" | "*" => number("Int") || number("Float"),
                _ => false,
            },
            ExpressionIR::UnaryIR(unary) => unary.operator == "-" && number("Int"),
            ExpressionIR::CallIR(call) => call.callee == "abs" && number("Int"),
            _ => false,
        }
}

/// Whether PostgreSQL can fail to compute the expression from its operands.
pub fn fails_on_postgres(expression: &ExpressionIR) -> bool {
    let is = |name| is_builtin(expression, name);
    let written = |arguments: &[ExpressionIR]| {
        (arguments.get(1)).is_some_and(|item| matches!(item, ExpressionIR::LiteralIR(_)))
    };
    decimals::checked(expression).is_some()
        || mysql_durations::raises(expression)
        || match expression {
            ExpressionIR::BinaryIR(binary) => match binary.operator.as_str() {
                "/" | "%" => true,
                "+" | "-" | "*" => is("Int") || is("Float"),
                _ => false,
            },
            ExpressionIR::UnaryIR(unary) => unary.operator == "-" && is("Int"),
            ExpressionIR::CastIR(cast) => decimals::conversion(cast).is_ok_and(|to| to.is_some()),
            ExpressionIR::CallIR(call) => match call.callee.as_str() {
                "abs" => is("Int"),
                "add_months" => true,
                "date_trunc" => call.arguments.first().and_then(str_value) == Some("week"),
                "lpad" | "matches" => !written(&call.arguments),
                _ => false,
            },
            _ => false,
        }
}

/// The number that an Int or Float constant is.
pub fn number(expression: &ExpressionIR) -> Option<f64> {
    match expression {
        ExpressionIR::UnaryIR(sign) if sign.operator == "-" => Some(-number(&sign.operand)?),
        ExpressionIR::UnaryIR(sign) if sign.operator == "+" => number(&sign.operand),
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Int(number) => Some(*number as f64),
            StaticValue::Float(number) => Some(*number),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the SQL of the expression holds a failure of Pietto's, where MySQL alone gives another
/// value. One of `lower` and `upper` fails only past max_allowed_packet.
pub fn raises_itself(expression: &ExpressionIR) -> bool {
    let is = |name| is_builtin(expression, name);
    mysql_checked(expression).is_some()
        || wide_integer(expression)
        || mysql_durations::raises(expression)
        || match expression {
            ExpressionIR::BinaryIR(binary) => match binary.operator.as_str() {
                "/" | "%" if is("Int") => {
                    _signed_int_literal(&binary.right).is_none_or(|divisor| divisor == 0)
                }
                "/" if is("Float") => true,
                _ => multiplies_guarded(expression) || divides_decimal(expression),
            },
            ExpressionIR::CallIR(call) => match call.callee.as_str() {
                "lpad" => may_pass_packet(&call.arguments),
                "add_months" => true,
                "date_trunc" => call.arguments.first().and_then(str_value) == Some("week"),
                _ => false,
            },
            _ => false,
        }
}

/// Whether an exact Decimal quotient or remainder fails for a zero divisor.
fn divides_decimal(expression: &ExpressionIR) -> bool {
    let ExpressionIR::BinaryIR(binary) = expression else {
        return false;
    };
    matches!(binary.operator.as_str(), "/" | "%")
        && decimals::can_be_zero(&binary.right)
        && (decimals::remainder(expression).is_some() || decimals::rounding(expression).is_some())
}

/// Whether an `lpad` may be longer than the 256 characters that each max_allowed_packet holds.
fn may_pass_packet(arguments: &[ExpressionIR]) -> bool {
    let width = arguments.get(1).and_then(_signed_int_literal);
    width.is_none_or(|width| width > 256)
}

/// Whether a conditional is a guard of `filter_guards` in a statement with an outer JOIN.
pub fn is_guard(node: &ConditionalIR) -> bool {
    matches!(&node.when_false, ExpressionIR::UnaryIR(other) if other.operator == NOT_SHOWN)
}

/// The place of the NULL of a guard in any other statement, which nothing in a source has.
pub fn no_place() -> Arc<SourceSpan> {
    Arc::new(SourceSpan {
        path: None,
        line: 0,
        column: 0,
        end_line: 0,
        end_column: 0,
    })
}

/// Holds whether the statement being written has an outer JOIN.
pub fn hold_outer_join(has_outer_join: bool) {
    FACTS.with_borrow_mut(|facts| facts.has_outer_join = has_outer_join);
}

/// Holds whether MySQL may read an index in an order for the statement being written.
pub fn hold_order(reads_in_order: bool) {
    FACTS.with_borrow_mut(|facts| facts.reads_in_order = reads_in_order);
}

/// Whether it may.
pub fn holds_order() -> bool {
    FACTS.with_borrow(|facts| facts.reads_in_order)
}

/// Whether the statement being written has one.
pub fn holds_outer_join() -> bool {
    FACTS.with_borrow(|facts| facts.has_outer_join)
}

/// `value` where none of the `failures` is true, each with its number. MySQL joins a LEFT JOIN as an
/// inner one where a condition is NULL without its row, and a CASE hides that from it: in a
/// statement with an outer JOIN the failures stand in a factor of 1. It comes first, as MySQL
/// computes no factor after a NULL that is a DECIMAL.
fn checked(failures: &[(String, u8)], value: &str) -> String {
    if holds_outer_join() {
        let factor = failures
            .iter()
            .rfold("1".to_owned(), |other, (test, number)| {
                format!("IF({test}, {}, {other})", mysql_raise(*number))
            });
        return format!("{factor} * ({value})");
    }
    let failures = failures
        .iter()
        .map(|(test, number)| format!("WHEN {test} THEN {} ", mysql_raise(*number)));
    format!("CASE {}ELSE {value} END", failures.collect::<String>())
}

/// A Float `/` that fails where PostgreSQL's does: MySQL's own gives NULL for a zero divisor and
/// 0 for a DOUBLE quotient of a non-zero value that rounds to zero. `* 1e0` tests the quotient in
/// DOUBLE: a column's type may be DECIMAL, whose quotient keeps the digits that MySQL computes.
/// That test comes first and alone holds the operands' own guards; `x` and `y` are the operands
/// without them, so a chain of operations does not multiply its SQL.
fn guarded_quotient([left, right]: [&str; 2], [x, y]: [&str; 2]) -> String {
    let underflow = format!("({left} * 1e0 / {right}) = 0 AND {x} <> 0");
    let by_zero = format!("{x} IS NOT NULL AND {y} = 0");
    checked(
        &[
            (underflow, MYSQL_FLOAT_UNDERFLOW),
            (by_zero, MYSQL_FLOAT_DIVISION_BY_ZERO),
        ],
        &format!("{x} / {y}"),
    )
}

/// A date or timestamp as a second read of it stands: the calendar calls in it have no guards,
/// which the first read holds, so nested calls do not multiply their SQL at each step.
pub(crate) fn unguarded_time(expression: &ExpressionIR) -> SqlResultOf<String> {
    if let Some(sql) = mysql_durations::read_again(expression, UNSHOWN.get())? {
        return Ok(sql);
    }
    match expression {
        _ if UNSHOWN.get() => _render_mysql_expression(expression, true),
        ExpressionIR::CallIR(call) if call.callee == "add_months" => {
            let months = _render_mysql_expression(&call.arguments[1], true)?;
            let value = unguarded_time(&call.arguments[0])?;
            Ok(format!("DATE_ADD({value}, INTERVAL {months} MONTH)"))
        }
        ExpressionIR::CallIR(call) if call.callee == "date_trunc" => {
            _render_date_trunc_call(call, false)
        }
        ExpressionIR::CallIR(call) if call.callee == "date_of" => {
            Ok(format!("DATE({})", unguarded_time(&call.arguments[0])?))
        }
        _ => _render_mysql_expression(expression, true),
    }
}

/// What stands for a value where the tests of its guard remove the row: of the same type and NULL
/// where the value is NULL for a missing row, by which MySQL joins a LEFT JOIN as an inner one. It
/// neither fails nor warns, since the MySQL route refuses a warning: what could computes with zeros.
pub fn unshown(value: &ExpressionIR) -> ExpressionIR {
    marked(NOT_SHOWN, value)
}

/// The unary `operator` over `operand`, of its type.
pub fn marked(operator: &str, operand: &ExpressionIR) -> ExpressionIR {
    ExpressionIR::UnaryIR(Arc::new(UnaryIR {
        span: operand.span().clone(),
        value_type: operand.value_type().clone(),
        operator: operator.to_owned(),
        operand: operand.clone(),
    }))
}

/// py: `sql/mysql_expressions.py:306`: `rendered` with an always-null number typed as Pietto
/// types it (D-12).
pub fn _number_operand(parent: &ExpressionIR, operand: &ExpressionIR, rendered: String) -> String {
    null_number_operand_sql(parent, operand, rendered, _NUMBER_SQL_TYPES)
}

/// py: `sql/mysql_expressions.py:314`: whether `/` divides an Int by an Int into an Int.
pub fn _is_integer_division(expression: &ExpressionIR) -> bool {
    let ExpressionIR::BinaryIR(binary) = expression else {
        return false;
    };
    binary.operator == "/"
        && [expression, &binary.left, &binary.right]
            .iter()
            .all(|part| is_builtin(part, "Int"))
}

/// A call can borrow its precomputed OVER text. An expanded key alone
/// can take several MiB, even when the key is shared by many calls.
fn over_text<'a>(spec: &WindowSpecIR, over: Option<&'a str>) -> SqlResultOf<Cow<'a, str>> {
    match over {
        Some(text) => Ok(Cow::Borrowed(text)),
        None => window_text(spec).map(Cow::Owned),
    }
}

pub(crate) fn window_text(spec: &WindowSpecIR) -> SqlResultOf<String> {
    let components =
        render_mysql_window_components(&spec.partition_by, &spec.order_by, spec.frame.as_ref())?;
    let mut text = String::with_capacity(
        2 + components.iter().map(String::len).sum::<usize>() + components.len().saturating_sub(1),
    );
    text.push('(');
    for (index, clause) in components.iter().enumerate() {
        if index > 0 {
            text.push(' ');
        }
        text.push_str(clause);
    }
    text.push(')');
    Ok(text)
}

/// py: `sql/mysql_expressions.py:324`: one independently validated private-MySQL window call
/// (the exact-type checks are the Rust types').
pub fn render_mysql_window_call(
    expression: &Arc<WindowCallIR>,
    over_sql: Option<&str>,
) -> SqlResultOf<String> {
    let identity = &expression.identity;
    if !identity.namespace.is_empty() {
        return Err(mysql_error(
            "MySQL window identity requires an empty namespace",
        ));
    }
    let name = identity.name.as_str();
    let Some(function) = lookup(_WINDOW_FUNCTION_NAMES, name) else {
        return Err(mysql_error("MySQL window identity is unsupported"));
    };
    if identity.role != WindowFunctionRoleIR::WindowFunction {
        return Err(mysql_error(
            "MySQL window identity requires the window role",
        ));
    }
    let arguments = &expression.arguments;
    let valid_arity = if _ZERO_ARGUMENT_WINDOW_FUNCTIONS.contains(&name) {
        arguments.is_empty()
    } else if matches!(name, "ntile" | "first_value" | "last_value") {
        arguments.len() == 1
    } else if name == "nth_value" {
        arguments.len() == 2
    } else {
        (1..=3).contains(&arguments.len())
    };
    if !valid_arity {
        return Err(mysql_error(format!(
            "MySQL window function {name} has invalid arity"
        )));
    }
    if arguments
        .iter()
        .any(|argument| matches!(argument, ExpressionIR::WindowCallIR(_)))
    {
        return Err(mysql_error(
            "MySQL window arguments contain an invalid expression",
        ));
    }
    let spec = &expression.spec;
    if spec.order_by.is_empty() {
        return Err(mysql_error(
            "MySQL window specification requires local ORDER BY",
        ));
    }
    if spec
        .partition_by
        .iter()
        .any(|partition| matches!(partition, ExpressionIR::WindowCallIR(_)))
    {
        return Err(mysql_error(
            "MySQL window partition contains an invalid expression",
        ));
    }
    _validate_mysql_window_order_items(&spec.order_by)?;
    let decision = decide_inline_window_target(expression, WindowTargetDialect::Mysql)?;
    if !decision.supported() {
        return Err(mysql_error(decision.failure_reason().unwrap_or_default()));
    }
    let null_treatment = expression.null_treatment;
    let nth_direction = expression.nth_direction;
    if matches!(
        name,
        "lag" | "lead" | "first_value" | "last_value" | "nth_value"
    ) {
        if null_treatment.is_none() {
            return Err(mysql_error("MySQL value window requires NULL treatment"));
        }
    } else if null_treatment.is_some() {
        return Err(mysql_error("MySQL function forbids NULL treatment"));
    }
    if name == "nth_value" {
        if nth_direction.is_none() {
            return Err(mysql_error("MySQL nth_value requires a direction"));
        }
    } else if nth_direction.is_some() {
        return Err(mysql_error("MySQL non-nth function forbids FROM direction"));
    }
    let argument_sql = arguments
        .iter()
        .map(|argument| _render_mysql_expression(argument, true))
        .collect::<SqlResultOf<Vec<_>>>()?
        .join(", ");
    let over_sql = over_text(spec, over_sql)?;
    if over_sql.is_empty() {
        return Err(mysql_error("MySQL window OVER SQL must be nonempty"));
    }
    let mut modifiers = Vec::new();
    if name == "nth_value" && expression.nth_direction_is_explicit {
        modifiers.push("FROM FIRST");
    }
    if null_treatment.is_some() && expression.null_treatment_is_explicit {
        modifiers.push("RESPECT NULLS");
    }
    let suffix = if modifiers.is_empty() {
        String::new()
    } else {
        format!(" {}", modifiers.join(" "))
    };
    let sql = format!("{function}({argument_sql}){suffix} OVER {over_sql}");
    if _SIGNED_WINDOW_FUNCTIONS.contains(&name) {
        // MySQL returns a rank or bucket as BIGINT UNSIGNED, which a binary operation over it
        // keeps (error 1690 below zero) and a set beside a signed operand makes DECIMAL;
        // project SQL casts it the same way.
        return Ok(format!("CAST({sql} AS SIGNED)"));
    }
    Ok(frame_guarded(name, spec, &over_sql, sql))
}

/// `value`, the calls of `function` over the window `over`, where a row lies on the side that a
/// frame without the current row looks at, and what an empty frame gives elsewhere.
fn frame_guarded(function: &str, spec: &WindowSpecIR, over: &str, value: String) -> String {
    let [call, test] = match guarded_side(function, spec) {
        None => return value,
        Some(FrameSide::Before) => MYSQL_ROW_BEFORE,
        Some(FrameSide::After) => MYSQL_ROW_AFTER,
    };
    let empty = if function == "count" { " ELSE 0" } else { "" };
    format!("CASE WHEN {call} OVER {over}{test} THEN {value}{empty} END")
}

/// The frame of a MIN or MAX over a window.
fn extreme_frame(call: &AggregateWindowCallIR) -> Frame {
    let spec = &call.spec;
    let end =
        |bound: &WindowFrameBoundIR| bound_distance(bound).map_or(Bound::Unbounded, Bound::At);
    let frame = spec.frame.as_deref();
    Frame {
        rows: frame.is_some_and(|frame| frame.unit == WindowFrameUnitIR::Rows)
            && !spec.order_by.is_empty(),
        ends: frame.map_or([Bound::Unbounded, Bound::At(0)], |frame| {
            [end(&frame.start), end(&frame.end)]
        }),
        empty: guarded_side(&call.function, spec).is_some(),
    }
}

/// A MIN or MAX over the window that `mysql_edges::running` says, and whether rows that tie in it can
/// have other values.
pub(crate) fn running_extreme(
    call: &AggregateWindowCallIR,
) -> Option<(AggregateWindowCallIR, bool)> {
    let [argument] = &call.arguments[..] else {
        return None;
    };
    let frame = extreme_frame(call);
    if !matches!(&*call.function, "min" | "max") || call.spec.order_by.is_empty() {
        return None;
    }
    // MySQL has no EXCLUDE, so its own frame is refused.
    let excludes = |frame: &Arc<WindowFrameIR>| frame.exclusion != WindowFrameExclusionIR::NoOthers;
    if call.spec.frame.as_ref().is_some_and(excludes) {
        return None;
    }
    let Running { reversed, peers } = running(frame.rows, frame.ends)?;
    let mut spec = (*call.spec).clone();
    for item in spec.order_by.iter_mut().filter(|_| reversed) {
        let item = Arc::make_mut(item);
        item.nulls_first = !item.nulls_first;
        item.direction_is_explicit = true;
        item.direction = match item.direction {
            OrderDirectionIR::Asc => OrderDirectionIR::Desc,
            OrderDirectionIR::Desc => OrderDirectionIR::Asc,
        };
    }
    let bound = |kind| Arc::new(WindowFrameBoundIR { kind, offset: None });
    spec.frame = Some(Arc::new(WindowFrameIR {
        unit: WindowFrameUnitIR::Rows,
        start: bound(WindowFrameBoundKindIR::UnboundedPreceding),
        end: bound(WindowFrameBoundKindIR::CurrentRow),
        exclusion: WindowFrameExclusionIR::NoOthers,
        frame_is_explicit: true,
        end_is_explicit: false,
        exclusion_is_explicit: false,
    }));
    let text = |value| _render_mysql_expression(value, true).ok();
    let value = text(argument);
    let tied = peers && (spec.order_by.iter()).all(|item| text(&item.expression) != value);
    let call = AggregateWindowCallIR {
        spec: Arc::new(spec),
        named_use: None,
        ..call.clone()
    };
    Some((call, tied))
}

/// As `running_extreme`, with the value for a last key where rows that tie can have others.
pub(crate) fn sorted_extreme(call: &AggregateWindowCallIR) -> Option<AggregateWindowCallIR> {
    let (mut call, tied) = running_extreme(call)?;
    if tied {
        let spec = Arc::make_mut(&mut call.spec);
        spec.order_by.push(Arc::new(WindowOrderItemIR {
            expression: call.arguments[0].clone(),
            direction: if call.function == "max" {
                OrderDirectionIR::Desc
            } else {
                OrderDirectionIR::Asc
            },
            direction_is_explicit: true,
            nulls_first: false,
            span: spec.span.clone(),
        }));
    }
    Some(call)
}

/// The parts of the SQL of an aggregate window that is a MIN or MAX: over its own window alone, or
/// the ones that MySQL reads `once`.
// server fault: extreme-from-the-edge-of-a-frame, min-beside-max-from-the-current-row
pub(crate) fn window_extreme(
    call: &AggregateWindowCallIR,
    once: bool,
) -> SqlResultOf<Option<Vec<Part>>> {
    let (function, spec) = (call.function.as_str(), &call.spec);
    let [argument] = &call.arguments[..] else {
        return Ok(None);
    };
    if !matches!(function, "min" | "max") {
        return Ok(None);
    }
    let text = |value| _render_mysql_expression(value, true);
    let key = match spec.order_by.first() {
        Some(item) if text(&item.expression)? == text(argument)? => Some(FirstKey {
            descending: item.direction == OrderDirectionIR::Desc,
            nulls_first: item.nulls_first,
        }),
        _ => None,
    };
    let nullable = argument.value_type().nullability != NullabilityIR::NonNull;
    let frame = extreme_frame(call);
    Ok(Some(if once {
        extreme(function, nullable, key, frame)
    } else {
        vec![mysql_edges::call(nullable, frame)]
    }))
}

/// The window of the whole partition of a call's row.
pub(crate) fn whole_partition(spec: &WindowSpecIR) -> SqlResultOf<String> {
    let components = render_mysql_window_components(&spec.partition_by, &[], None)?;
    Ok(format!("({})", components.join(" ")))
}

/// py: `sql/mysql_expressions.py:429`: the five admitted aggregate windows. `extreme` has the parts
/// of a MIN or MAX, and `whole_partition` or its name.
pub fn render_mysql_aggregate_window_call(
    expression: &Arc<AggregateWindowCallIR>,
    over_sql: Option<&str>,
    extreme: Option<(&[Part], &str)>,
) -> SqlResultOf<String> {
    let aggregate = Arc::new(AggregateCallIR {
        span: expression.span.clone(),
        value_type: expression.value_type.clone(),
        function: expression.function.clone(),
        arguments: expression.arguments.clone(),
        order_by: Vec::new(),
        or_zero: false,
    });
    let spec = &expression.spec;
    if let Some(refusal) = range_offset_refusal(spec, WindowTargetDialect::Mysql) {
        return Err(mysql_error(refusal));
    }
    let aggregate_sql = _render_aggregate_call(&aggregate, true)?;
    let over_sql = over_text(spec, over_sql)?;
    if over_sql.is_empty() {
        return Err(mysql_error(
            "MySQL aggregate window OVER SQL must be nonempty",
        ));
    }
    let window = ExpressionIR::AggregateWindowCallIR(expression.clone());
    let sql = if let Some(sql) = exact_fraction(&window, &format!(" OVER {over_sql}"))? {
        sql
    } else if let Some(value) = split_summand(&expression.function, &expression.arguments) {
        let sql = split_sum(
            &_render_mysql_expression(value, true)?,
            &format!(" OVER {over_sql}"),
        )?;
        checked_integer(&sql)
    } else if totals_float(&expression.function, &expression.arguments) {
        float_total(
            &expression.function,
            &_render_mysql_expression(&expression.arguments[0], true)?,
            &format!(" OVER {over_sql}"),
        )
    } else if mysql_durations::totals(&window) {
        mysql_durations::total(&format!("{aggregate_sql} OVER {over_sql}"), false)
    } else if expression.function == "avg" && is_builtin(&expression.arguments[0], "Duration") {
        let value = _render_mysql_expression(&expression.arguments[0], true)?;
        mysql_durations::average(&value, &format!(" OVER {over_sql}"))
    } else if let Some(own) = window_extreme(expression, false)? {
        let value = _render_mysql_expression(&expression.arguments[0], true)?;
        let (parts, whole_sql) = extreme.unwrap_or((&own, ""));
        let function = expression.function.to_ascii_uppercase();
        let sql = parts.iter().map(|part| match *part {
            Part::Text(text) => text.to_owned(),
            Part::Value => value.clone(),
            Part::Extreme(false) => format!("{aggregate_sql} OVER {over_sql}"),
            Part::Extreme(true) => format!("{function}(COALESCE({value})) OVER {over_sql}"),
            Part::First => format!("FIRST_VALUE({value}) OVER {over_sql}"),
            Part::Last => format!("LAST_VALUE({value}) OVER {over_sql}"),
            Part::Whole => format!("{aggregate_sql} OVER {whole_sql}"),
        });
        let zero = extreme_zero(&expression.function, &expression.arguments);
        sql.collect::<String>() + zero
    } else {
        format!("{aggregate_sql} OVER {over_sql}")
    };
    // An empty frame has no value to add either.
    Ok(or_zero(
        frame_guarded(&expression.function, spec, &over_sql, sql),
        expression.or_zero,
        &expression.arguments,
        "0e0",
    ))
}

/// py: `sql/mysql_expressions.py:459`
pub fn render_mysql_window_components(
    partition_by: &[ExpressionIR],
    order_by: &[Arc<WindowOrderItemIR>],
    frame: Option<&Arc<WindowFrameIR>>,
) -> SqlResultOf<Vec<String>> {
    _validate_mysql_window_order_items(order_by)?;
    // No differential has witnessed a computed Text key (a `let` key) yet. A field that is a
    // GROUP BY key is shown by ANY_VALUE.
    let is_field = |key: &ExpressionIR| match key {
        ExpressionIR::FieldRefIR(_) => true,
        ExpressionIR::AggregateCallIR(call) if call.function == "any_value" => {
            matches!(call.arguments[..], [ExpressionIR::FieldRefIR(_)])
        }
        _ => false,
    };
    if partition_by
        .iter()
        .chain(order_by.iter().map(|item| &item.expression))
        .any(|key| is_text(key) && !is_field(key))
    {
        return Err(mysql_error(
            "MySQL does not support a computed Text window key",
        ));
    }
    let mut clauses = Vec::new();
    if !partition_by.is_empty() {
        // MySQL finds a key by the SQL of its output, which converts a computed Decimal.
        let partitions = partition_by.iter().map(|key| {
            let sql = _render_mysql_expression(key, true)?;
            let converts = !output_raises(key);
            let sql = if converts { output_sql(key, sql) } else { sql };
            Ok(canonical_key(key, sql))
        });
        clauses.push(format!(
            "PARTITION BY {}",
            partitions.collect::<SqlResultOf<Vec<_>>>()?.join(", ")
        ));
    }
    if !order_by.is_empty() {
        let items = order_by
            .iter()
            .map(|item| _render_mysql_window_order_item(item));
        clauses.push(format!(
            "ORDER BY {}",
            items.collect::<SqlResultOf<Vec<_>>>()?.join(", ")
        ));
    }
    if let Some(frame) = frame {
        clauses.push(_render_mysql_window_frame(frame)?);
    }
    Ok(clauses)
}

/// py: `sql/mysql_expressions.py:497`
pub fn _render_mysql_window_frame(frame: &WindowFrameIR) -> SqlResultOf<String> {
    let offset_bounds: Vec<&Arc<WindowFrameBoundIR>> = [&frame.start, &frame.end]
        .into_iter()
        .filter(|bound| {
            matches!(
                bound.kind,
                WindowFrameBoundKindIR::OffsetPreceding | WindowFrameBoundKindIR::OffsetFollowing
            )
        })
        .collect();
    if frame.unit == WindowFrameUnitIR::Groups && !offset_bounds.is_empty() {
        return Err(mysql_error(MYSQL_GROUPS_OFFSET_REFUSAL));
    }
    if offset_bounds.iter().any(|bound| {
        bound
            .offset
            .as_ref()
            .and_then(int_literal)
            .is_none_or(|value| value < 0)
    }) {
        return Err(mysql_error(
            "MySQL frame offsets require nonnegative Int literals",
        ));
    }
    // MySQL frames never exclude a row, which is EXCLUDE NO OTHERS, and MySQL refuses an
    // EXCLUDE clause, so the clause is left out.
    if frame.exclusion != WindowFrameExclusionIR::NoOthers {
        return Err(mysql_error(MYSQL_EXCLUDE_REFUSAL));
    }
    let start = _render_mysql_window_frame_bound(&frame.start)?;
    let end = _render_mysql_window_frame_bound(&frame.end)?;
    // Without an offset a GROUPS bound is the current row's peer group or a partition end, as
    // the same RANGE bound is; MySQL refuses GROUPS.
    let unit = if frame.unit == WindowFrameUnitIR::Groups {
        "RANGE"
    } else {
        frame.unit.value()
    };
    if frame.frame_is_explicit && !frame.end_is_explicit {
        return Ok(format!("{unit} {start}"));
    }
    Ok(format!("{unit} BETWEEN {start} AND {end}"))
}

/// py: `sql/mysql_expressions.py:536`
pub fn _render_mysql_window_frame_bound(bound: &WindowFrameBoundIR) -> SqlResultOf<String> {
    let suffix = match bound.kind {
        WindowFrameBoundKindIR::OffsetPreceding => "PRECEDING",
        WindowFrameBoundKindIR::OffsetFollowing => "FOLLOWING",
        kind => return Ok(kind.value().to_owned()),
    };
    let offset = bound
        .offset
        .as_ref()
        .ok_or_else(|| mysql_error("MySQL window offset bound requires an offset"))?;
    Ok(format!(
        "{} {suffix}",
        _render_mysql_expression(offset, true)?
    ))
}

/// py: `sql/mysql_expressions.py:548` (the exact-type checks are the Rust types').
pub fn _validate_mysql_window_order_items(order_by: &[Arc<WindowOrderItemIR>]) -> SqlResultOf<()> {
    for item in order_by {
        if matches!(item.expression, ExpressionIR::WindowCallIR(_)) {
            return Err(mysql_error(
                "MySQL window order contains an invalid expression",
            ));
        }
        if !item.direction_is_explicit && item.direction != OrderDirectionIR::Asc {
            return Err(mysql_error(
                "MySQL omitted window order direction must resolve to ASC",
            ));
        }
    }
    Ok(())
}

/// py: `sql/mysql_expressions.py:575`
pub fn _render_mysql_window_order_item(item: &WindowOrderItemIR) -> SqlResultOf<String> {
    order_key_sql(
        NullOrderDialect::MySql,
        &item.expression,
        &_render_mysql_expression(&item.expression, true)?,
        true,
        item.direction,
        item.nulls_first,
    )
}

/// The value whose COALESCE alone `mysql_ctes` writes, for an index that MySQL may read wrong.
fn uncoalesced(argument: &ExpressionIR) -> &ExpressionIR {
    match argument {
        ExpressionIR::CallIR(call) if call.callee == "coalesce" && call.arguments.len() == 1 => {
            &call.arguments[0]
        }
        _ => argument,
    }
}

fn uncoalesced_arguments(call: &AggregateCallIR) -> Vec<ExpressionIR> {
    call.arguments.iter().map(uncoalesced).cloned().collect()
}

fn contract(expression: &AggregateCallIR) -> bool {
    aggregate_call_contract(
        &expression.function,
        &uncoalesced_arguments(expression),
        &expression.value_type,
        &[],
        false,
    )
}

/// py: `sql/mysql_expressions.py:582`
pub fn _render_aggregate_call(
    expression: &Arc<AggregateCallIR>,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    let function = expression.function.as_str();
    match function {
        "string_agg" => return Err(mysql_error("MySQL aggregate string_agg is not supported")),
        // MySQL SUM of an integer is DECIMAL, not a checked bigint; a later MySQL catch-up
        // owns it.
        "filtered_sum" => {
            return Err(mysql_error(
                "MySQL conditional sum of an Int argument is not supported; write the test in the argument: `sum(x if test else 0)`",
            ));
        }
        "filtered_count" => {
            // COUNT is a BIGINT on MySQL too; a NULL test takes no branch, so it matches no
            // row (Phase73 differential on both targets).
            if !contract(expression) {
                return Err(mysql_error(
                    "MySQL conditional count violates its IR contract",
                ));
            }
            return Ok(format!(
                "COUNT(CASE WHEN {} THEN 1 END)",
                _render_mysql_expression(&expression.arguments[0], false)?
            ));
        }
        "group_any" | "group_all" => {
            // The PostgreSQL form, which a two-engine differential matched: an integer 0/1,
            // the computed-Bool wire type; a NULL test takes no `WHEN` branch.
            if !contract(expression) {
                return Err(mysql_error(
                    "MySQL test of a group violates its IR contract",
                ));
            }
            return Ok(render_group_test(
                function,
                &_render_mysql_expression(&expression.arguments[0], false)?,
            ));
        }
        TOTALLED => return Ok("NULL".to_owned()),
        // The statement groups by the canonical value of each key.
        "grouping" | "grouping_id" => {
            let mut digits = Vec::new();
            let (mut keys, mut totals) = (Vec::new(), 0_u64);
            for (place, key) in (0..expression.arguments.len())
                .rev()
                .zip(&expression.arguments)
            {
                if is_totalled(key) {
                    totals += 1 << place;
                    continue;
                }
                let key = canonical_key(key, render_group_key(key, &KEYS)?);
                digits.push(format!("GROUPING({key}) * {}", 1_u64 << place));
                keys.push(key);
            }
            return Ok(if totals == 0 {
                format!("GROUPING({})", keys.join(", "))
            } else {
                digits.push(totals.to_string());
                format!("({})", digits.join(" + "))
            });
        }
        // A computed GROUP BY key (`mysql_relations::read_group_keys`).
        "group_key" => {
            let key = &expression.arguments[0];
            let sql = _render_mysql_expression(key, false)?;
            // MySQL's MIN reads a Text such as CONCAT(name, CAST(n AS CHAR)) as latin1;
            // ANY_VALUE, which returns its argument, keeps the characters.
            // server fault: group-key-unknown-in-having, text-key-read-as-latin1
            return Ok(if is_builtin(key, "Text") {
                format!("MIN(ANY_VALUE({sql}))")
            } else {
                format!("MIN({sql})")
            });
        }
        // A Float of an output (`relations::one_zero`).
        "one_zero" => {
            let sql = _render_mysql_expression(&expression.arguments[0], true)?;
            return Ok(format!("{sql}{FILE_ONE_ZERO}"));
        }
        // A GROUP BY key as an output shows it (`mysql_relations::read_group_keys`): the
        // statement groups by another value (`canonical_key`).
        "any_value" => {
            return Ok(format!(
                "ANY_VALUE({})",
                _render_mysql_expression(&expression.arguments[0], false)?
            ));
        }
        // A window in a derived table is the planned MySQL route.
        "first" | "last" => {
            return Err(mysql_error(
                "MySQL has no ordered first or last yet; emit with --dialect postgres",
            ));
        }
        // Over the rows that `mysql_relations::render_mysql_ranked` ranks.
        "median" | "quantile" => return ranked_quantile(expression),
        _ => {}
    }
    let sql = if function == "count_distinct_tuple" {
        _render_count_distinct_tuple_aggregate(expression)?
    } else if function == "count" {
        _render_count_aggregate(expression, allow_grouped_aggregate)?
    } else if function == "count_distinct" {
        _render_count_distinct_aggregate(expression)?
    } else if lookup(_SPREAD_AGGREGATES, function).is_some() {
        _render_spread_aggregate(expression)?
    } else if let Some(function_name) = lookup(_EXTREMA_AGGREGATE_NAMES, function) {
        _render_extrema_aggregate(expression, function_name, allow_grouped_aggregate)?
    } else {
        let Some(function_name) = lookup(_NUMERIC_AGGREGATE_NAMES, function) else {
            return Err(mysql_error(format!(
                "Unsupported MySQL aggregate call: {function}"
            )));
        };
        _render_numeric_aggregate(expression, function_name, allow_grouped_aggregate)?
    };
    if !aggregate_call_contract(
        function,
        &uncoalesced_arguments(expression),
        &expression.value_type,
        &expression.order_by,
        allow_grouped_aggregate,
    ) {
        return Err(mysql_error("MySQL aggregate call violates its IR contract"));
    }
    Ok(or_zero(
        sql,
        expression.or_zero,
        &expression.arguments,
        "0e0",
    ))
}

/// A `median` or `quantile` with the rank and the count of its values as its last arguments.
fn ranked_quantile(expression: &AggregateCallIR) -> SqlResultOf<String> {
    let [value, fraction @ .., rank, count] = expression.arguments.as_slice() else {
        return Err(mysql_error("MySQL quantile without a rank"));
    };
    let (function, value_type) = (expression.function.as_str(), &expression.value_type);
    if !aggregate_call_contract(function, &expression.arguments, value_type, &[], false) {
        return Err(mysql_error("MySQL aggregate call violates its IR contract"));
    }
    let (between, half) = match _builtin_type_name(value) {
        Some("Int") => (Between::Images, "0.5e0"),
        Some("Float") => (Between::Mean, "0.5e0"),
        _ => {
            let digits = value.value_type().digits.0;
            let places = digits.and_then(|_| quantile_places(&expression.arguments)).ok_or_else(|| {
                mysql_error(format!(
                    "MySQL aggregate {function} of a bare Decimal is not supported: MySQL can drop decimal places of a product without an error, and only the digits of a declared Decimal(p, s) tell whether it does"
                ))
            })?;
            (Between::Exact(places), "0.5")
        }
    };
    let fraction = match fraction.first() {
        Some(fraction) => _render_mysql_expression(fraction, true)?,
        None => half.to_owned(),
    };
    let rank = _render_mysql_expression(rank, true)?;
    let count = _render_mysql_expression(count, true)?;
    let nullable = value.value_type().nullability != NullabilityIR::NonNull;
    let value = _render_mysql_expression(value, true)?;
    Ok(quantiles::mysql(
        between,
        &value,
        &fraction,
        (&rank, &count),
        nullable,
        "",
    ))
}

/// py: `sql/mysql_expressions.py:670`
pub fn _render_count_aggregate(
    expression: &AggregateCallIR,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    if !_has_builtin_type(&expression.value_type, "Int", NullabilityIR::NonNull) {
        return Err(mysql_error(
            "MySQL aggregate count expects Int non-null result",
        ));
    }
    if expression.arguments.is_empty() {
        return Ok("COUNT(*)".to_owned());
    }
    if expression.arguments.len() != 1 {
        return Err(mysql_error(
            "MySQL aggregate count expects 0 or 1 argument(s)",
        ));
    }
    let argument = &expression.arguments[0];
    if let ExpressionIR::FieldRefIR(field) = argument
        && field.field.is_some()
        && !(field.value_type.canonical_kind == TypeKindIR::Builtin
            && field.value_type.canonical_name != "Any")
    {
        return Err(mysql_error(
            "MySQL aggregate count supports only concrete non-Any field arguments",
        ));
    }
    if !_is_count_argument_expression(argument, allow_grouped_aggregate) {
        return Err(mysql_error(
            "MySQL aggregate count expects a direct field argument or approved field-bearing expression argument",
        ));
    }
    Ok(format!(
        "COUNT({})",
        _render_mysql_expression(argument, true)?
    ))
}

/// py: `sql/mysql_expressions.py:703`
pub fn _render_count_distinct_aggregate(expression: &AggregateCallIR) -> SqlResultOf<String> {
    if !_has_builtin_type(&expression.value_type, "Int", NullabilityIR::NonNull) {
        return Err(mysql_error(
            "MySQL aggregate count_distinct expects Int non-null result",
        ));
    }
    if expression.arguments.len() != 1 {
        return Err(mysql_error(
            "MySQL aggregate count_distinct expects 1 argument(s)",
        ));
    }
    let argument = &expression.arguments[0];
    if let ExpressionIR::FieldRefIR(field) = uncoalesced(argument) {
        if field.field.is_none() {
            return Err(mysql_error(
                "MySQL aggregate count_distinct expects a resolved field argument",
            ));
        }
        if field.value_type.canonical_kind != TypeKindIR::Builtin
            || !_SUPPORTED_COUNT_DISTINCT_ARGUMENT_TYPES
                .contains(&field.value_type.canonical_name.as_str())
        {
            return Err(mysql_error(
                "MySQL aggregate count_distinct supports only Bool, Int, Float, Decimal, Text, Date, Timestamp, or UUID field arguments",
            ));
        }
    } else if !matches!(argument, ExpressionIR::ConditionalIR(_))
        && !_is_count_distinct_text_transform_argument(argument)
    {
        return Err(mysql_error(
            "MySQL aggregate count_distinct expects a direct field or lower/trim Text transform argument",
        ));
    }
    let sql = _render_mysql_expression(argument, true)?;
    let collate = if is_text(argument) {
        BINARY_COLLATE
    } else {
        ""
    };
    let count = format!("COUNT(DISTINCT {sql}{collate})");
    Ok(least_count(&[(argument, sql)], count))
}

/// `count`, the COUNT(DISTINCT ..) of `arguments` with their SQL, or 0 where one that MySQL
/// computes once is NULL (`known_late`), which it does not see. Where each row has the same ones the
/// answer is 0 or 1, and `count` is every row in a session with `big_tables=on`.
// server fault: null-counted-as-distinct
fn least_count(arguments: &[(&ExpressionIR, String)], count: String) -> String {
    let late = |argument: &ExpressionIR| {
        FACTS.with_borrow(|facts| known_late(argument, &facts.constants, &facts.late))
    };
    let same = |argument: &ExpressionIR| {
        FACTS.with_borrow(|facts| {
            let missed = facts.missed.get(&facts.reader);
            // An outer JOIN leaves a column its value or None.
            arguments.len() == 1 && is_output_of(argument, &facts.unfilled)
                || missed.is_some_and(|missed| has_one_value(argument, &facts.unfilled, missed))
        })
    };
    let single = (arguments.iter()).all(|(argument, _)| same(argument))
        && arguments.iter().any(|(argument, _)| late(argument));
    let counts: String = (arguments.iter())
        .filter(|(argument, _)| {
            single || argument.value_type().nullability != NullabilityIR::NonNull && late(argument)
        })
        .map(|(_, sql)| format!("COUNT({sql}), "))
        .collect();
    if single {
        format!("LEAST({counts}1)")
    } else if counts.is_empty() {
        count
    } else {
        format!("LEAST({counts}{count})")
    }
}

/// py: `sql/mysql_expressions.py:735`: native COUNT(DISTINCT a, b), which a two-engine
/// differential matched to PostgreSQL's record count.
pub fn _render_count_distinct_tuple_aggregate(expression: &AggregateCallIR) -> SqlResultOf<String> {
    if !contract(expression) {
        return Err(mysql_error(
            "MySQL aggregate count_distinct_tuple violates its IR contract",
        ));
    }
    let arguments = (expression.arguments.iter())
        .map(|argument| Ok((argument, _render_mysql_expression(argument, true)?)))
        .collect::<SqlResultOf<Vec<_>>>()?;
    let keys: Vec<_> = (arguments.iter())
        .map(|(argument, sql)| canonical_key(argument, sql.clone()))
        .collect();
    let count = format!("COUNT(DISTINCT {})", keys.join(", "));
    Ok(least_count(&arguments, count))
}

/// py: `sql/mysql_expressions.py:755`
pub fn _render_numeric_aggregate(
    expression: &AggregateCallIR,
    function_name: &str,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    let function = &expression.function;
    if expression.arguments.len() != 1 {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} expects 1 argument(s)"
        )));
    }
    let argument = &expression.arguments[0];
    if is_builtin(argument, "Duration") {
        let argument_sql = _render_mysql_expression(argument, true)?;
        if function == "avg" {
            return Ok(mysql_durations::average(&argument_sql, ""));
        }
        let sum = format!("{function_name}({argument_sql})");
        // A window tests the total with its OVER.
        return Ok(if allow_grouped_aggregate {
            sum
        } else {
            mysql_durations::total(&sum, UNSHOWN.get())
        });
    }
    let Some(argument_type) = _numeric_aggregate_argument_type(argument, allow_grouped_aggregate)
    else {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} expects a field-only Int, Float, or Decimal expression argument"
        )));
    };
    let expected_result_type = if argument_type == "Decimal" {
        "Decimal"
    } else if function == "sum" && argument_type == "Int" {
        "Int"
    } else {
        "Float"
    };
    let result = &expression.value_type;
    if !_has_builtin_type(result, expected_result_type, NullabilityIR::Nullable)
        && !(function == "sum"
            && _has_builtin_type(result, expected_result_type, NullabilityIR::NonNull))
    {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} result type does not match approved logical shape"
        )));
    }
    if !allow_grouped_aggregate && split_summand(function, &expression.arguments).is_some() {
        // Without GROUP BY the accumulator itself is never stored.
        if !FACTS.with_borrow(|facts| facts.grouped) {
            return Ok(format!("SUM({})", render_operand(argument, true, true)?));
        }
        return split_sum(&_render_mysql_expression(argument, true)?, "");
    }
    let mut argument_sql = _render_mysql_expression(argument, true)?;
    if function == "avg" && argument_type == "Int" {
        // MySQL AVG of an integer is an exact decimal; Pietto says Float.
        argument_sql = format!("CAST({argument_sql} AS DOUBLE)");
    }
    if argument_type == "Float" {
        return Ok(float_total(function, &argument_sql, ""));
    }
    Ok(format!("{function_name}({argument_sql})"))
}

/// A stored SUM can lose digits before its result is tested. Fewer than 2^63 inputs add at
/// most 19 digits. Split a wider input into two signed parts, each of at most 33 digits.
// server fault: decimal-total-cut-at-65-digits
fn split_summand<'a>(function: &str, arguments: &'a [ExpressionIR]) -> Option<&'a ExpressionIR> {
    let [value] = arguments else { return None };
    (function == "sum"
        && is_builtin(value, "Int")
        && !digits_written(value).is_ok_and(|(precision, ..)| precision <= 46))
    .then_some(value)
}

fn split_sum(value: &str, over: &str) -> SqlResultOf<String> {
    const UNIT: &str = "100000000000000000000000000000000";
    render::fits(2 * (value.len() + over.len()), over_limit)?;
    // TRUNCATE and % both round toward zero. The division is exact at every session scale.
    Ok(format!(
        "(SUM(CAST(TRUNCATE({value}, -32) / {UNIT} AS DECIMAL(33, 0))){over} * {UNIT} + SUM({value} % {UNIT}){over})"
    ))
}

/// A Float total that fails instead of being wrong. MySQL 8.4.12 raises no error when a DOUBLE
/// SUM overflows: it gives the client 0.0, and a temporary table or a window keeps the largest
/// DOUBLE. The sum of the halves is in range when the sum is; doubled, it is that sum, or error
/// 1690 past the largest DOUBLE, whatever stored it. A sum below 1e300, which no DOUBLE
/// overflow gives, is read as it is: halves lose the last bit of a subnormal value, and a file's
/// column may hold DECIMAL or BIGINT values, whose own sum is exact within 65 digits (a grouped
/// or window DECIMAL sum past them is cut to 65 nines in silence). `+ 0e0` drops the sign that a
/// temporary table keeps of a sum of negative zeros. A window's sums read one named window,
/// as MySQL computes each OVER clause that repeats a window's text apart.
// server fault: float-sum-past-the-largest
fn float_total(function: &str, argument: &str, over: &str) -> String {
    let sum = format_args!("SUM({argument}){over}");
    let total = format!(
        "CASE WHEN ABS({sum}) < 1e300 THEN {sum} + 0e0 ELSE SUM({argument} * 0.5e0){over} * 2e0 END"
    );
    if function == "sum" {
        return total;
    }
    format!("{total} / COUNT({argument}){over}")
}

/// py: `sql/mysql_expressions.py:797`
pub fn _numeric_aggregate_argument_type(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> Option<String> {
    let (expression_type, has_field, has_literal) =
        _numeric_aggregate_argument_shape(expression, allow_grouped_aggregate);
    expression_type.filter(|_| has_field || !has_literal)
}

/// py: `sql/mysql_expressions.py:812`: (builtin type, has resolved field, has number literal).
pub fn _numeric_aggregate_argument_shape(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> (Option<String>, bool, bool) {
    const NONE: (Option<String>, bool, bool) = (None, false, false);
    let Some(expression_type) = _builtin_type_name(expression)
        .filter(|name| _SUPPORTED_NUMERIC_AGGREGATE_ARGUMENT_TYPES.contains(name))
    else {
        return NONE;
    };
    let typed = Some(expression_type.to_owned());
    match expression {
        ExpressionIR::FieldRefIR(field) => {
            if field.field.is_none() {
                return NONE;
            }
            (typed, true, false)
        }
        ExpressionIR::AggregateCallIR(_) if allow_grouped_aggregate => (typed, true, false),
        // The IR contract of the call checks each branch.
        ExpressionIR::ConditionalIR(_) if !allow_grouped_aggregate => (typed, true, false),
        ExpressionIR::LiteralIR(literal) if literal_is(&literal.value, expression_type) => {
            (typed, false, true)
        }
        // `Float(...)` of what a total reads.
        ExpressionIR::CastIR(cast) if expression_type == "Float" => {
            let (operand_type, has_field, has_literal) =
                _numeric_aggregate_argument_shape(&cast.value, allow_grouped_aggregate);
            if operand_type.is_none() {
                return NONE;
            }
            (typed, has_field, has_literal)
        }
        ExpressionIR::UnaryIR(unary) => {
            if lookup(_UNARY_OPERATORS, &unary.operator).is_none() {
                return NONE;
            }
            let (operand_type, has_field, has_literal) =
                _numeric_aggregate_argument_shape(&unary.operand, allow_grouped_aggregate);
            if operand_type.as_deref() != Some(expression_type) {
                return NONE;
            }
            (typed, has_field, has_literal)
        }
        ExpressionIR::BinaryIR(binary) => {
            if !matches!(binary.operator.as_str(), "+" | "-" | "*") {
                return NONE;
            }
            let (left_type, left_has_field, left_has_literal) =
                _numeric_aggregate_argument_shape(&binary.left, allow_grouped_aggregate);
            let (right_type, right_has_field, right_has_literal) =
                _numeric_aggregate_argument_shape(&binary.right, allow_grouped_aggregate);
            let (Some(left_type), Some(right_type)) = (left_type, right_type) else {
                return NONE;
            };
            let combined = (
                typed,
                left_has_field || right_has_field,
                left_has_literal || right_has_literal,
            );
            let operands = [left_type.as_str(), right_type.as_str()];
            match expression_type {
                "Decimal" => {
                    if operands
                        .iter()
                        .any(|item| !matches!(*item, "Decimal" | "Int"))
                        || !operands.contains(&"Decimal")
                    {
                        return NONE;
                    }
                    combined
                }
                "Int" if operands == ["Int", "Int"] => combined,
                "Float" if operands.iter().all(|item| matches!(*item, "Int" | "Float")) => combined,
                _ => NONE,
            }
        }
        _ => NONE,
    }
}

/// py: `sql/mysql_expressions.py:892`
pub fn _is_count_distinct_text_transform_argument(expression: &ExpressionIR) -> bool {
    let ExpressionIR::CallIR(call) = expression else {
        return false;
    };
    if !is_builtin(expression, "Text")
        || !_COUNT_DISTINCT_TRANSFORM_NAMES.contains(&call.callee.as_str())
        || call.callee_symbol.as_deref() != Some(&callable_symbol(&call.callee))
        || call.arguments.len() != 1
    {
        return false;
    }
    let argument = &call.arguments[0];
    if let ExpressionIR::FieldRefIR(field) = argument {
        return field.field.is_some() && is_builtin(argument, "Text");
    }
    _is_count_distinct_text_transform_argument(argument)
}

/// py: `sql/mysql_expressions.py:910`
pub fn _is_count_argument_expression(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> bool {
    let (is_valid, has_field) =
        _count_argument_expression_shape(expression, allow_grouped_aggregate);
    is_valid && has_field
}

/// py: `sql/mysql_expressions.py:921`: (valid shape, has resolved field leaf).
pub fn _count_argument_expression_shape(
    expression: &ExpressionIR,
    allow_grouped_aggregate: bool,
) -> (bool, bool) {
    if matches!(_builtin_type_name(expression), None | Some("Any")) {
        return (false, false);
    }
    match expression {
        ExpressionIR::FieldRefIR(field) => (field.field.is_some(), field.field.is_some()),
        ExpressionIR::AggregateCallIR(_) if allow_grouped_aggregate => (true, true),
        // The IR contract of the call checks each branch.
        ExpressionIR::ConditionalIR(_) if !allow_grouped_aggregate => (true, true),
        ExpressionIR::LiteralIR(_) => (true, false),
        ExpressionIR::CastIR(cast) if _builtin_type_name(expression) == Some("Float") => {
            _count_argument_expression_shape(&cast.value, allow_grouped_aggregate)
        }
        ExpressionIR::UnaryIR(unary) => {
            if lookup(_UNARY_OPERATORS, &unary.operator).is_none() {
                return (false, false);
            }
            _count_argument_expression_shape(&unary.operand, allow_grouped_aggregate)
        }
        ExpressionIR::BinaryIR(binary) => {
            if !matches!(
                binary.operator.as_str(),
                "+" | "-" | "*" | "%" | "and" | "or"
            ) {
                return (false, false);
            }
            let (left_valid, left_has_field) =
                _count_argument_expression_shape(&binary.left, allow_grouped_aggregate);
            let (right_valid, right_has_field) =
                _count_argument_expression_shape(&binary.right, allow_grouped_aggregate);
            (left_valid && right_valid, left_has_field || right_has_field)
        }
        ExpressionIR::CallIR(call) => {
            if !_COUNT_EXPRESSION_CALL_NAMES.contains(&call.callee.as_str())
                || call.callee_symbol.as_deref() != Some(&callable_symbol(&call.callee))
                || call.arguments.len() != 1
            {
                return (false, false);
            }
            _count_argument_expression_shape(&call.arguments[0], allow_grouped_aggregate)
        }
        _ => (false, false),
    }
}

/// py: `sql/mysql_expressions.py:973`
pub fn _render_extrema_aggregate(
    expression: &AggregateCallIR,
    function_name: &str,
    allow_grouped_aggregate: bool,
) -> SqlResultOf<String> {
    let function = &expression.function;
    if expression.arguments.len() != 1 {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} expects 1 argument(s)"
        )));
    }
    let argument = &expression.arguments[0];
    // An ordinary call also reads the value of a whole `let:` name written in (PL.48 (3)),
    // which its IR contract checks; a window reads a field.
    if allow_grouped_aggregate
        && !(matches!(argument, ExpressionIR::FieldRefIR(field) if field.field.is_some())
            || matches!(argument, ExpressionIR::AggregateCallIR(_)))
    {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} expects a direct field argument"
        )));
    }
    let argument_type = argument.value_type();
    if argument_type.canonical_kind != TypeKindIR::Builtin
        || !_SUPPORTED_EXTREMA_AGGREGATE_ARGUMENT_TYPES
            .contains(&argument_type.canonical_name.as_str())
    {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} supports only Int, Float, Decimal, Date, or Timestamp field arguments"
        )));
    }
    if !_has_builtin_type(
        &expression.value_type,
        &argument_type.canonical_name,
        NullabilityIR::Nullable,
    ) {
        return Err(mysql_error(format!(
            "MySQL aggregate {function} result type does not match approved logical shape"
        )));
    }
    Ok(format!(
        "{function_name}({})",
        _render_mysql_expression(argument, true)?
    ))
}

/// py: `sql/mysql_expressions.py:1015`: the sample (SAMP) and population (POP) forms of the
/// variance aggregates; MySQL's STD, STDDEV and VARIANCE are never emitted.
pub const _SPREAD_AGGREGATES: &[(&str, &str)] = &[
    ("stddev", "STDDEV_SAMP"),
    ("variance", "VAR_SAMP"),
    ("pvariance", "VAR_POP"),
    ("pstdev", "STDDEV_POP"),
];

/// py: `sql/mysql_expressions.py:1023`
pub fn _render_spread_aggregate(expression: &AggregateCallIR) -> SqlResultOf<String> {
    let function = expression.function.as_str();
    let invalid = || {
        mysql_error(format!(
            "MySQL aggregate {function} violates its IR contract"
        ))
    };
    let [argument] = expression.arguments.as_slice() else {
        return Err(invalid());
    };
    if !contract(expression) {
        return Err(invalid());
    }
    if argument.value_type().canonical_name != "Float" {
        // MySQL computes BIGINT input in DOUBLE, which loses Int accuracy. `stddev` keeps its
        // earlier text.
        return Err(mysql_error(format!(
            "MySQL aggregate {function} of an Int argument is not supported{}",
            if function == "stddev" {
                ""
            } else {
                "; emit with --dialect postgres"
            }
        )));
    }
    Ok(format!(
        "{}({})",
        lookup(_SPREAD_AGGREGATES, function).ok_or_else(invalid)?,
        _render_mysql_expression(argument, true)?
    ))
}

/// py: `sql/mysql_expressions.py:1055`
pub fn _render_call(expression: &Arc<CallIR>) -> SqlResultOf<String> {
    let callee = expression.callee.as_str();
    let whole = ExpressionIR::CallIR(expression.clone());
    if callee == "matches"
        && (expression.value_type.canonical_kind != TypeKindIR::Builtin
            || expression.value_type.canonical_name != "Bool"
            || expression.arguments.iter().any(|argument| {
                let tag = argument.value_type();
                tag.canonical_kind != TypeKindIR::Builtin || tag.canonical_name != "Text"
            }))
    {
        return Err(mysql_error("Unsupported MySQL function call: matches"));
    }
    if expression.callee_symbol.as_deref() != Some(&callable_symbol(callee)) {
        return Err(mysql_error(format!(
            "Unsupported MySQL function identity: {callee}"
        )));
    }
    if matches!(callee, "coalesce" | "concat") {
        // `Ctes` reads a `nullif` through a COALESCE of it alone.
        if expression.arguments.len() < 1 + usize::from(callee == "concat") {
            return Err(mysql_error(format!(
                "MySQL function {callee} expects at least 2 argument(s)"
            )));
        }
        let mut arguments = (expression.arguments.iter().map(|argument| {
            Ok(_number_operand(
                &whole,
                argument,
                render_operand(argument, true, is_builtin(&whole, "Int"))?,
            ))
        }))
        .collect::<SqlResultOf<Vec<_>>>()?;
        if callee == "concat" && expression.arguments.iter().all(is_untyped_null) {
            arguments[0] = null_text(&arguments[0]);
        }
        return Ok(format!(
            "{}({})",
            callee.to_ascii_uppercase(),
            arguments.join(", ")
        ));
    }
    match callee {
        "round" => return _render_round_call(expression),
        "date_trunc" => return _render_date_trunc_call(expression, true),
        "same_value" => {
            if expression.arguments.len() != 2 {
                return Err(mysql_error(
                    "MySQL function same_value expects 2 argument(s)",
                ));
            }
            let operands = [&expression.arguments[0], &expression.arguments[1]];
            let text = text_beside_none(operands);
            let sql = tested(callee, &operands, |sql| match text {
                Some(text) => format!("LENGTH({}) <=> NULL", sql[text]),
                None => format!("{} <=> {}", sql[0], sql[1]),
            })?;
            return Ok(format!("({sql})"));
        }
        "now" => {
            if !expression.arguments.is_empty() {
                return Err(mysql_error("MySQL function now expects 0 argument(s)"));
            }
            // The statement's start as a UTC civil Timestamp with microseconds in every
            // session time zone, as PostgreSQL's form is.
            return Ok("UTC_TIMESTAMP(6)".to_owned());
        }
        _ => {}
    }
    if let Some(sql) = mysql_durations::call(expression, UNSHOWN.get())? {
        return Ok(sql);
    }
    let unsupported = || mysql_error(format!("Unsupported MySQL function call: {callee}"));
    let expected_arity = lookup(_FUNCTION_ARITIES, callee).ok_or_else(unsupported)?;
    if expression.arguments.len() as i64 != expected_arity {
        return Err(mysql_error(format!(
            "MySQL function {callee} expects {expected_arity} argument(s)"
        )));
    }
    let operands: Vec<_> = expression.arguments.iter().collect();
    let collated = if callee == "nullif" {
        collates(&operands)
    } else {
        vec![false; operands.len()]
    };
    let arguments = (operands.iter().zip(collated).enumerate())
        .map(|(position, (&argument, collate))| {
            let mut sql =
                render_operand(argument, true, callee == "abs" && is_builtin(&whole, "Int"))?;
            if callee == "nullif" {
                sql = _number_operand(&whole, argument, sql);
            }
            if position == 0 && KEEPS_TYPE.contains(&callee) && is_untyped_null(argument) {
                sql = match _builtin_type_name(&whole) {
                    Some("Bool" | "Int" | "Duration") => format!("CAST({sql} AS SIGNED)"),
                    Some("Decimal") => format!("CAST({sql} AS DECIMAL)"),
                    Some("Float") => format!("CAST({sql} AS DOUBLE)"),
                    Some("Text") => null_text(&sql),
                    _ if is_enum(&whole) => null_text(&sql),
                    _ => sql,
                };
            }
            if collate {
                sql.push_str(BINARY_COLLATE);
            }
            Ok(sql)
        })
        .collect::<SqlResultOf<Vec<_>>>()?;
    Ok(match (callee, arguments.as_slice()) {
        ("nullif", [first, second]) => {
            // server fault: nullif-of-a-time-loses-digits
            // MySQL types a temporal NULLIF as VARCHAR, and reads it as a number,
            // losing digits, where a temporal is needed; cast its text instead.
            let sql = match _builtin_type_name(&whole) {
                Some("Timestamp" | "Instant") => {
                    format!("CAST(CAST(NULLIF({first}, {second}) AS CHAR) AS DATETIME(6))")
                }
                Some("Date") => format!("CAST(CAST(NULLIF({first}, {second}) AS CHAR) AS DATE)"),
                // server fault: nullif-of-a-computed-constant
                // Where the numbers have two MySQL types, `IS NULL` of this NULLIF takes a constant
                // that MySQL computes once for NULL. COALESCE reads the value instead.
                Some("Int" | "Float" | "Decimal")
                    if is_computed_once(&expression.arguments[0], &|_| false) =>
                {
                    format!("COALESCE(NULLIF({first}, {second}))")
                }
                _ => format!("NULLIF({first}, {second})"),
            };
            // In the NULLIF the zero is lost where MySQL gives a constant beside an integer column the
            // type of the column.
            match decimals::zero_beside(expression) {
                Some(zero) => format!("({sql}{zero})"),
                None => sql,
            }
        }
        ("substr", [text, start, count]) => format!("SUBSTRING({text}, {start}, {count})"),
        ("replace", [text, from, to]) => format!("REPLACE({text}, {from}, {to})"),
        ("matches", [text, pattern]) => format!("REGEXP_LIKE({text}, {pattern}, 'c')"),
        // INSTR compares under its first argument's collation.
        ("contains", [text, needle]) if is_untyped_null(operands[0]) => {
            format!("INSTR({}, {needle}) > 0", null_text(text))
        }
        ("contains", [text, needle]) => format!("INSTR({text}{BINARY_COLLATE}, {needle}) > 0"),
        ("starts_with" | "ends_with", [text, part]) => {
            let side = if callee == "starts_with" {
                "LEFT"
            } else {
                "RIGHT"
            };
            let [end, part_key] = collates(&operands)[..] else {
                return Err(unsupported());
            };
            let collate = |written: bool| if written { BINARY_COLLATE } else { "" };
            format!(
                "{side}({text}, CHAR_LENGTH({part})){} = {part}{}",
                collate(end),
                collate(part_key)
            )
        }
        ("date_of", [value]) => format!("DATE({value})"),
        ("lpad", [text, width, _]) if UNSHOWN.get() && may_pass_packet(&expression.arguments) => {
            format!("LEFT({text}, {width} * 0)")
        }
        ("lpad", [text, width, fill]) => {
            if !expression
                .arguments
                .last()
                .is_some_and(one_character_text_literal)
            {
                return Err(mysql_error(
                    "MySQL function lpad needs a one-character Text literal fill",
                ));
            }
            // MySQL LPAD truncates a longer text and is NULL for a negative width; Pietto's
            // lpad keeps the text. It is NULL past max_allowed_packet as well, which holds 256
            // characters at least.
            let checked = may_pass_packet(&expression.arguments);
            let copies = if checked { (4, 3) } else { (3, 2) };
            render::fits(copies.0 * text.len() + copies.1 * width.len(), over_limit)?;
            let mut padded = format!("LPAD({text}, {width}, {fill})");
            if checked {
                padded = format!(
                    "COALESCE({padded}, CASE WHEN {text} IS NOT NULL AND {width} IS NOT NULL THEN {} END)",
                    mysql_raise(MYSQL_LPAD_RESULT_LIMIT)
                );
            }
            format!("CASE WHEN CHAR_LENGTH({text}) >= {width} THEN {text} ELSE {padded} END")
        }
        ("add_months", [date, months]) if UNSHOWN.get() => {
            format!("DATE_ADD({date}, INTERVAL {months} * 0 MONTH)")
        }
        // MySQL clamps the day to the end of a shorter month. Its own result after 9999-12-31 is
        // NULL, and one before 1000-01-01 is a date. The guard is in the months, so that the
        // call stays a DATETIME(6).
        ("add_months", [value, months])
            if [&whole, &expression.arguments[0]]
                .into_iter()
                .all(|value| _builtin_type_name(value) == Some("Timestamp")) =>
        {
            let again = unguarded_time(&expression.arguments[0])?;
            format!(
                "DATE_ADD({value}, INTERVAL CASE WHEN {months} NOT BETWEEN TIMESTAMPDIFF(MONTH, {again}, TIMESTAMP '1000-01-01 00:00:00') AND TIMESTAMPDIFF(MONTH, {again}, TIMESTAMP '9999-12-31 23:59:59.499999') THEN {} ELSE {months} END MONTH)",
                mysql_raise(MYSQL_TIMESTAMP_OUT_OF_RANGE)
            )
        }
        ("add_months", _)
            if [&whole, &expression.arguments[0]]
                .into_iter()
                .any(|value| _builtin_type_name(value) == Some("Timestamp")) =>
        {
            return Err(mysql_error(
                "MySQL function add_months has an invalid typed shape",
            ));
        }
        // The guard of a Date reads the date once, as MySQL merges the tables that a query reads:
        // the date is the last one that the months can take, plus the days from it, a sum that
        // fails for more than 0 days, then the same from the day before the first.
        ("add_months", [date, months]) => {
            let last = format!(
                "DATE_SUB(DATE '9999-12-31', INTERVAL LEAST(GREATEST({months}, 0), 108000) MONTH)"
            );
            let before = format!(
                "DATE_SUB(DATE '0999-12-31', INTERVAL GREATEST(LEAST({months}, 0), -108000) MONTH)"
            );
            format!(
                "DATE_ADD(DATE_SUB({before}, INTERVAL {MYSQL_DATE_RAISE}({before}, DATE_ADD({last}, INTERVAL {MYSQL_DATE_RAISE}({date}, {last}) + 6) - 9223372036854775807 DAY)) + 7) - 9223372036854775807 - 1 DAY), INTERVAL {months} MONTH)"
            )
        }
        // The months between the two calendar months, less one where so many months put the
        // first value after the second. TIMESTAMPDIFF(MONTH, a, b) itself does not move the day
        // to the end of a shorter month.
        ("months_between", [a, b]) => {
            let (c, d) = (
                unguarded_time(&expression.arguments[0])?,
                unguarded_time(&expression.arguments[1])?,
            );
            let months = |a: &str, b: &str| {
                format!(
                    "TIMESTAMPDIFF(MONTH, DATE '0001-01-01', {b}) - TIMESTAMPDIFF(MONTH, DATE '0001-01-01', {a})"
                )
            };
            format!(
                "CAST({} - (DATE_ADD({c}, INTERVAL {} MONTH) > {d}) AS SIGNED)",
                months(a, b),
                months(&c, &d)
            )
        }
        (part, [value]) if let Some((open, close)) = lookup(_DATE_PARTS, part) => {
            let part_sql = format!("{open}{value}{close}");
            // MySQL types YEAR(x) as its unsigned YEAR (1901-2155), which a table
            // cannot store for other years; project SQL casts each part the same way.
            if matches!(part, "year" | "iso_year") {
                format!("CAST({part_sql} AS SIGNED)")
            } else {
                part_sql
            }
        }
        ("lower" | "upper", [text]) if may_be_cut(callee, &expression.arguments[0], true) => {
            render::fits(7 * text.len(), over_limit)?;
            whole_case_sql(callee, text)
        }
        ("abs", [value]) if UNSHOWN.get() && is_builtin(&whole, "Int") => {
            format!("ABS({value} * 0)")
        }
        (_, [value]) => format!(
            "{}({value})",
            lookup(_FUNCTION_NAMES, callee).ok_or_else(unsupported)?
        ),
        _ => return Err(unsupported()),
    })
}

/// Letters whose pair is one byte longer in UTF-8. MySQL's LOWER and UPPER write each pair over the
/// text that they read, so under a `utf8mb4_0900` or `unicode_520` collation such a letter ends the
/// text, unless pairs that are shorter came before it.
// server fault: text-cut-at-a-longer-letter
const LONGER_LOWER: &[char] = &['Ⱥ', 'Ⱦ'];
const LONGER_UPPER: &[char] = &[
    'ȿ', 'ɀ', 'ɐ', 'ɑ', 'ɒ', 'ɜ', 'ɡ', 'ɥ', 'ɦ', 'ɪ', 'ɫ', 'ɬ', 'ɱ', 'ɽ', 'ʇ', 'ʝ', 'ʞ',
];

/// Whether MySQL's `function` (`lower` or `upper`) can cut the Text value `expression`: whether the
/// value may hold a letter whose pair is longer. `alone`: no other text can give the whole value a
/// collation that is not this one's.
fn may_be_cut(function: &str, expression: &ExpressionIR, alone: bool) -> bool {
    let any = |parts: &[ExpressionIR]| {
        let texts = || parts.iter().filter(|part| !is_builtin(part, "Int"));
        let literal = |part: &&ExpressionIR| matches!(part, ExpressionIR::LiteralIR(_));
        let alone = alone && texts().filter(|part| !literal(part)).count() < 2;
        texts().any(|part| may_be_cut(function, part, alone))
    };
    match expression {
        ExpressionIR::LiteralIR(literal) => match &literal.value {
            StaticValue::Str(text) => text.contains(if function == "lower" {
                LONGER_LOWER
            } else {
                LONGER_UPPER
            }),
            _ => false,
        },
        ExpressionIR::ConditionalIR(node) => {
            any(&[node.when_true.clone(), node.when_false.clone()])
        }
        ExpressionIR::CastIR(node) => !is_builtin(&node.value, "Int"),
        ExpressionIR::CallIR(call) => match call.callee.as_str() {
            // Its value is whole and holds no letter that it changes under its own collation.
            // Another collation's function may change more, so a text beside it ends that.
            callee if callee == function => !alone,
            "trim" | "substr" => any(call.arguments.get(..1).unwrap_or_default()),
            // A COLLATE at the value takes its own collation away.
            "nullif" => {
                let operands: Vec<_> = call.arguments.iter().collect();
                let alone = alone && collates(&operands).first() != Some(&true);
                (operands.first()).is_some_and(|value| may_be_cut(function, value, alone))
            }
            "concat" | "coalesce" | "replace" | "lpad" => any(&call.arguments),
            _ => true,
        },
        _ => true,
    }
}

/// MySQL's LOWER or UPPER of the whole of `text`, in every character set and collation. Where the
/// plain function returns fewer characters than it read, the other branch first makes room.
///
/// The last branch reads a copy, which REVERSE makes in every character set, without the packet
/// limit of CONCAT and without a literal, whose collation would follow the connection: the function
/// writes over the text that it reads, and the reads of a column that MySQL merged into its reader
/// share one text, so `UPPER(y) = y` was true for every `y`. The test needs no copy, as its second
/// half reads `text` anew.
fn whole_case_sql(function: &str, text: &str) -> String {
    let name = function.to_ascii_uppercase();
    let whole = if function == "lower" {
        // Two letters: replace each by its pair, which LOWER gives behind an `İ`, whose own pair
        // is one byte. LPAD makes the letters in the text's character set, and the type stays
        // that of the text, which an index on this expression needs.
        let mut whole = text.to_owned();
        for letter in LONGER_LOWER {
            let hex: String = letter
                .encode_utf8(&mut [0; 4])
                .bytes()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            whole = format!(
                "REPLACE({whole}, X'{hex}', RIGHT(LOWER(LPAD(LPAD(LEFT({text}, 0), 1, X'{hex}'), 2, X'c4b0')), 1))"
            );
        }
        format!("LOWER({whole})")
    } else {
        // Seventeen letters: an `ı`, whose pair is one byte, before the text for each character.
        format!("RIGHT(UPPER(LPAD({text}, CHAR_LENGTH({text}) * 2, X'c4b1')), CHAR_LENGTH({text}))")
    };
    // The first branch is NULL only past max_allowed_packet. ELT keeps the type and the collation,
    // and UUID_TO_BIN fails with its argument in the message, where MySQL reaches it.
    let test = format!("CHAR_LENGTH({name}({text})) < CHAR_LENGTH({text})");
    let whole = format!(
        "COALESCE({whole}, ELT(UUID_TO_BIN(_utf8mb4 'Pietto: {function}() of a text too long for max_allowed_packet'), {text}))"
    );
    let copy = format!("{name}(REVERSE(REVERSE({text})))");
    if holds_outer_join() {
        // An IF is NULL to MySQL where both of its values are (`checked`).
        return format!("IF({test}, CONCAT({whole}, LEFT({text}, 0)), {copy})");
    }
    format!("CASE WHEN {test} THEN {whole} ELSE {copy} END")
}

/// Whether MySQL's SQL of `expression` chooses among values, a CASE, COALESCE or NULLIF, in a
/// statement with an outer JOIN: another one leaves out no row.
pub fn is_choice(expression: &ExpressionIR) -> bool {
    match expression {
        ExpressionIR::ConditionalIR(node) => !is_guard(node),
        _ if decimals::mysql_chooses(expression) => true,
        ExpressionIR::CallIR(call) => match call.callee.as_str() {
            "coalesce" | "nullif" | "lpad" => true,
            "round" => is_builtin(expression, "Float"),
            _ => false,
        },
        _ => false,
    }
}

/// Whether one of the expressions holds an `any` within an `any`.
pub fn nests_any(expressions: &[&ExpressionIR]) -> bool {
    let is_any = |node: &&ExpressionIR| matches!(node, ExpressionIR::ExistsIR(_));
    (_ir_nodes(expressions.iter().copied().cloned().collect())
        .iter()
        .filter(is_any))
    .any(|any| _ir_nodes(vec![any.clone()]).iter().filter(is_any).count() > 1)
}

/// Whether MySQL computes an expression once for all rows: it reads only columns that are
/// `constant` and is no bare literal.
pub fn is_computed_once(
    expression: &ExpressionIR,
    constant: &dyn Fn(&ExpressionIR) -> bool,
) -> bool {
    let mut own = Vec::new();
    !matches!(expression, ExpressionIR::LiteralIR(_))
        && (_ir_nodes(vec![expression.clone()]).iter()).all(|node| match node {
            // An `any` reads its own rows once: only a column outside it can change its answer.
            ExpressionIR::ExistsIR(any) => {
                own.push(any.binding.clone());
                true
            }
            ExpressionIR::AnyFieldIR(field) if own.contains(&field.binding) => true,
            ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_) => constant(node),
            ExpressionIR::AggregateCallIR(_)
            | ExpressionIR::AggregateWindowCallIR(_)
            | ExpressionIR::WindowCallIR(_) => false,
            _ => true,
        })
}

/// What makes MySQL compare a Text value by its code points, whatever a column's collation.
pub const BINARY_COLLATE: &str = " COLLATE utf8mb4_0900_bin";

/// A NULL that has a collation as a Text and the label of an enum have.
fn null_text(sql: &str) -> String {
    format!("CAST({sql} AS CHAR CHARACTER SET utf8mb4){BINARY_COLLATE}")
}

/// Whether an expression has Text values. A COLLATE on a bare NULL is error 1253.
pub(crate) fn is_text(expression: &ExpressionIR) -> bool {
    is_builtin(expression, "Text") && !is_untyped_null(expression)
}

/// `FACTS.enums` of the type of an enum value.
fn labels_of<T>(
    value: &ExpressionIR,
    read: impl FnOnce(&[String]) -> SqlResultOf<T>,
) -> SqlResultOf<T> {
    let name = &value.value_type().canonical_name;
    FACTS.with_borrow(|facts| match facts.enums.get(name) {
        Some(labels) => read(labels),
        None => Err(mysql_error(format!(
            "MySQL SQL has no declaration of enum {name}"
        ))),
    })
}

/// The place, from 1, of the label `sql` of the enum `value` in its declaration, by which MySQL then
/// orders it: a column may be a VARCHAR, and MySQL makes one of an ENUM in a COALESCE, a window
/// function or a set. FIELD gives 0 for None.
pub(crate) fn enum_place(value: &ExpressionIR, sql: &str) -> SqlResultOf<String> {
    labels_of(value, |labels| {
        let labels = (labels.iter())
            .map(|label| _render_text_literal(label))
            .collect::<SqlResultOf<Vec<_>>>()?;
        Ok(format!(
            "NULLIF(FIELD(CAST({sql} AS CHAR CHARACTER SET utf8mb4){BINARY_COLLATE}, {}), 0)",
            labels.join(", ")
        ))
    })
}

/// `enum_place` of a label that the query writes, or of its `None`.
fn enum_label_place(value: &ExpressionIR, label: &StaticValue) -> SqlResultOf<String> {
    let StaticValue::Str(label) = label else {
        return Ok("NULL".to_owned());
    };
    labels_of(value, |labels| {
        (labels.iter().position(|item| **label == **item))
            .map(|at| (at + 1).to_string())
            .ok_or_else(|| mysql_error("MySQL SQL compares an enum with a text that is no label"))
    })
}

/// Whether an expression has the labels of an enum, which MySQL compares as it does a Text.
pub(crate) fn is_enum(expression: &ExpressionIR) -> bool {
    expression.value_type().canonical_kind == TypeKindIR::Enum && !is_untyped_null(expression)
}

/// The place of a text beside None. A text can join two collations, also in a column of a view. MySQL then
/// refuses `x <=> NULL` (error 1267), but not the same test of its length.
fn text_beside_none(operands: [&ExpressionIR; 2]) -> Option<usize> {
    let at = usize::from(operands[0].is_null_literal());
    let text = operands[at];
    (operands[1 - at].is_null_literal()
        && (is_text(text) || is_enum(text) || is_builtin(text, "Any")))
    .then_some(at)
}

/// Whether a Text literal beside a value spells a `Date`, a `Timestamp` or a `UUID`.
fn is_civil(value: &ExpressionIR) -> bool {
    is_time(value) || is_builtin(value, "UUID")
}

/// Whether the collation of a column can hold one of the texts that MySQL compares here for equal to
/// another one: a Text for one that the column has, or two labels of an enum.
pub(super) fn are_alike(operands: &[&ExpressionIR]) -> bool {
    if operands.iter().any(|operand| is_civil(operand)) {
        return false;
    }
    match operands.iter().find(|operand| is_enum(operand)) {
        Some(label) => labels_of(label, |labels| Ok(holds_alike_texts(labels))).unwrap_or(true),
        None => operands.iter().any(|operand| is_text(operand)),
    }
}

/// Which operands of one comparison take `BINARY_COLLATE`: each Text literal, and any other Text
/// or enum operand beside one that is no literal. So a column compared with literals stays plain,
/// and an index on a column of that collation serves the comparison.
fn collates(operands: &[&ExpressionIR]) -> Vec<bool> {
    if operands.iter().any(|operand| is_civil(operand)) {
        return vec![false; operands.len()];
    }
    let is_literal = |operand: &ExpressionIR| matches!(operand, ExpressionIR::LiteralIR(_));
    let literals = operands
        .iter()
        .filter(|operand| is_literal(operand))
        .count();
    operands
        .iter()
        .map(|operand| {
            (is_text(operand) || is_enum(operand))
                && (is_literal(operand) || literals + 1 < operands.len())
        })
        .collect()
}

/// The operands with a COLLATE at those that take one.
fn collated(operands: &[String], taken: &[bool]) -> Vec<String> {
    (operands.iter().zip(taken))
        .map(|(sql, taken)| sql.clone() + if *taken { BINARY_COLLATE } else { "" })
        .collect()
}

/// How SQL writes the operands of the comparison `test`, which stands at `place`: as `collates` says,
/// but for the texts of two rows (`TextColumns::collates`).
fn text_collates(test: &str, operands: &[&ExpressionIR], place: Place) -> Collates {
    let at = collates(operands);
    let literals = (operands.iter()).filter(|operand| is_literal(operand));
    let key = matches!(place, Place::Key(Kept::True | Kept::False) | Place::Or);
    let texts = operands.iter().all(|operand| is_text(operand));
    let rerun = RERUN.with_borrow(|rerun| rerun.as_ref().and_then(|rerun| rerun.binding.clone()));
    if !key || !texts || literals.count() + 1 >= operands.len() {
        return Collates {
            at,
            ..Collates::default()
        };
    }
    let equal = matches!(test, "==" | "same_value")
        && matches!(place, Place::Key(Kept::True) | Place::Or)
        && (rerun.is_some() || !KEYED.get())
        && !operands.iter().any(|operand| reads_relation(operand));
    FACTS.with_borrow(|facts| {
        (facts.text_columns).collates(test, operands, &facts.reader, rerun.as_deref(), equal)
    })
}

/// py: `sql/mysql_expressions.py:1148`
pub fn _render_round_call(expression: &Arc<CallIR>) -> SqlResultOf<String> {
    if !matches!(expression.arguments.len(), 1 | 2) {
        return Err(mysql_error(
            "MySQL function round expects 1 or 2 argument(s)",
        ));
    }
    let whole = ExpressionIR::CallIR(expression.clone());
    let value = &expression.arguments[0];
    let value_kind = _builtin_type_name(value);
    if !matches!(value_kind, Some("Decimal" | "Float")) || !_same_value_type(&whole, value) {
        return Err(mysql_error(
            "MySQL supports round only for Decimal and Float",
        ));
    }
    if value_kind == Some("Float") {
        if expression.arguments.len() != 1 {
            return Err(mysql_error(
                "MySQL function round(Float) expects 1 argument",
            ));
        }
        // MySQL ROUND of a DOUBLE follows the C library, which may round half to even; this is
        // PostgreSQL's half away from zero, on the same value. The first copy is computed first.
        let value_sql = _render_mysql_expression(value, true)?;
        let again = repeated(|| _render_mysql_expression(value, true))?;
        render::fits(value_sql.len() + 4 * again.len(), over_limit)?;
        let trunc_sql = format!("TRUNCATE({again}, 0)");
        return Ok(format!(
            "CASE WHEN ABS({value_sql} - {trunc_sql}) >= 0.5 THEN {trunc_sql} + CASE WHEN {again} < 0 THEN -1.0 ELSE 1.0 END ELSE {trunc_sql} END"
        ));
    }
    if expression.arguments.len() == 1 {
        return Ok(format!("ROUND({})", _render_mysql_expression(value, true)?));
    }
    let scale = &expression.arguments[1];
    if !_approved_round_scale(scale) {
        return Err(mysql_error(
            "MySQL function round scale must be an Int literal from -30 to 30",
        ));
    }
    let value = _render_mysql_expression(value, true)?;
    let sql = format!("ROUND({value}, {})", _render_mysql_expression(scale, true)?);
    Ok(match decimals::zero_beside(expression) {
        Some(zero) => format!("({sql}{zero})"),
        None => sql,
    })
}

/// The address of an expression node, Python's `id()` of it.
pub fn node_id(expression: &ExpressionIR) -> usize {
    match expression {
        ExpressionIR::AggregateCallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::LiteralIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::FieldRefIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::AnyFieldIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ExistsIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::CallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::UnaryIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ConditionalIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::MembershipIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::CastIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::BinaryIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ComparisonIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::BetweenIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::IsNullIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::WindowCallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::AggregateWindowCallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ExpressionIRBase(node) => Arc::as_ptr(node).addr(),
    }
}

/// Whether both servers hold a value as a DOUBLE: each Float is one, since a Float literal has an
/// exponent in MySQL SQL and a CAST in PostgreSQL SQL.
pub fn is_mysql_double(expression: &ExpressionIR) -> bool {
    is_builtin(expression, "Float")
}

/// native: a key of GROUP BY, PARTITION BY or a COUNT(DISTINCT a, b) as MySQL compares it, with
/// one zero for a Float (`FILE_ONE_ZERO`) and by its code points for a Text or an enum. A
/// COUNT(DISTINCT a) alone never told -0.0 and 0.0 apart.
pub fn canonical_key(key: &ExpressionIR, sql: String) -> String {
    if is_text(key) || is_enum(key) {
        sql + BINARY_COLLATE
    } else if is_mysql_double(key) {
        format!("{sql}{FILE_ONE_ZERO}")
    } else {
        sql
    }
}

/// Whether `canonical_key` is another value than the key, which a statement then cannot read by
/// the key itself. It can read an enum's, as its GROUP BY has the plain key too.
pub fn has_canonical_key(key: &ExpressionIR) -> bool {
    is_text(key) || is_mysql_double(key)
}

/// py: `sql/mysql_expressions.py:1305`: the IR values `roots` and each expression inside them,
/// in pre-order.
pub fn _ir_nodes(roots: Vec<ExpressionIR>) -> Vec<ExpressionIR> {
    source_order(roots).collect()
}

/// py: `sql/mysql_expressions.py:1320`: truncate a civil Date or Timestamp to the start of its
/// unit, rebuilding the value from its parts or from the whole units before it (MySQL has no
/// date_trunc). `guarded`: the call fails where its week starts before the first date; else it is
/// a second read of the value, as [`unguarded_time`] says.
pub fn _render_date_trunc_call(expression: &Arc<CallIR>, guarded: bool) -> SqlResultOf<String> {
    if expression.arguments.len() != 2 {
        return Err(mysql_error(
            "MySQL function date_trunc expects 2 argument(s)",
        ));
    }
    let (unit, value) = (&expression.arguments[0], &expression.arguments[1]);
    let unit = match unit {
        ExpressionIR::LiteralIR(literal) if is_builtin(unit, "Text") => match &literal.value {
            StaticValue::Str(unit) => &**unit,
            _ => {
                return Err(mysql_error(
                    "MySQL function date_trunc unit must be a Text literal",
                ));
            }
        },
        _ => {
            return Err(mysql_error(
                "MySQL function date_trunc unit must be a Text literal",
            ));
        }
    };
    let whole = ExpressionIR::CallIR(expression.clone());
    let value_kind = _builtin_type_name(value);
    if !matches!(value_kind, Some("Date" | "Timestamp")) || !_same_value_type(&whole, value) {
        return Err(mysql_error(
            "MySQL function date_trunc has an invalid typed shape",
        ));
    }
    let date = value_kind == Some("Date");
    let units: &[&str] = if date {
        &["year", "quarter", "month", "week", "day"]
    } else {
        &[
            "year", "quarter", "month", "week", "day", "hour", "minute", "second",
        ]
    };
    if !units.contains(&unit) {
        return Err(mysql_error("MySQL function date_trunc unit is unsupported"));
    }
    let x = if guarded {
        _render_mysql_expression(value, true)?
    } else {
        unguarded_time(value)?
    };
    if matches!(unit, "quarter" | "week" | "second") {
        // The units from the first Monday, a first day of a year too, to the value.
        let name = unit.to_ascii_uppercase();
        let read = |value: &str| format!("TIMESTAMPDIFF({name}, DATE '0001-01-01', {value})");
        let units = if guarded && unit == "week" && !UNSHOWN.get() {
            // Only the week of 1000-01-01 starts before the first date. A comparison of a column that
            // is never NULL is true for a row that an outer JOIN lacks (MySQL 8.4.13), DATE() is NULL.
            // server fault: compared-time-without-its-row
            let failure = if date {
                MYSQL_DATE_OUT_OF_RANGE
            } else {
                MYSQL_TIMESTAMP_OUT_OF_RANGE
            };
            format!(
                "CASE WHEN DATE({x}) < DATE '1000-01-06' THEN {} ELSE {} END",
                mysql_raise(failure),
                read(&unguarded_time(value)?)
            )
        } else {
            read(&x)
        };
        let epoch = if date {
            "DATE '0001-01-01'"
        } else {
            "TIMESTAMP '0001-01-01 00:00:00.000000'"
        };
        return Ok(format!("DATE_ADD({epoch}, INTERVAL {units} {name})"));
    }
    // Each unit but day repeats the value, so a date_trunc inside it would grow the SQL
    // exponentially with nesting.
    if unit != "day"
        && _ir_nodes(vec![value.clone()])
            .iter()
            .any(|node| matches!(node, ExpressionIR::CallIR(call) if call.callee == "date_trunc"))
    {
        return Err(mysql_error(format!(
            "MySQL function date_trunc with unit {unit} repeats its value, which must not hold another date_trunc"
        )));
    }
    let day = if date {
        x.clone()
    } else {
        format!("DATE({x})")
    };
    let date_sql = match unit {
        "year" => format!("DATE_SUB({day}, INTERVAL (DAYOFYEAR({x}) - 1) DAY)"),
        "month" => format!("DATE_SUB({day}, INTERVAL (DAYOFMONTH({x}) - 1) DAY)"),
        "day" => day,
        "hour" => format!("{day}, MAKETIME(HOUR({x}), 0, 0)"),
        _ => format!("{day}, MAKETIME(HOUR({x}), MINUTE({x}), 0)"),
    };
    Ok(if date {
        date_sql
    } else {
        // TIMESTAMP() alone has no fractional digits; a Timestamp is DATETIME(6).
        format!("CAST(TIMESTAMP({date_sql}) AS DATETIME(6))")
    })
}

// py: `sql/mysql_expressions.py:1373` `_approved_round_scale`, `:1391` `_same_value_type` and
// `:967` `_builtin_type_name` are the PostgreSQL module's, line for line; this module uses those.

/// py: `sql/mysql_expressions.py:1400`
pub fn _supported_operator(
    supported: &[(&str, &'static str)],
    operator: &str,
    kind: &str,
) -> SqlResultOf<&'static str> {
    lookup(supported, operator)
        .ok_or_else(|| mysql_error(format!("Unsupported MySQL {kind} operator: {operator}")))
}
