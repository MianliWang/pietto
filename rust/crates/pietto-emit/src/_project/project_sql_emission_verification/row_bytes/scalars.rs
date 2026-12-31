//! Re-read of scalar values: operators, lists, conditions, constants and parameter reads.

use super::*;
use crate::_project::project_sql_emission_verification::scalars::{
    _divides_guarded, _holds_guard, _null_tests, _reads_slot, _zero_test, splits, zero_operand,
};

/// A MySQL guard after its opening: each operand's position and the text after it.
type Guard = [(usize, &'static str, &'static str)];

/// MC.05: the guarded MySQL Float product.
const PRODUCT_GUARD: &Guard = &[
    (0, "arithmetic_operator", " * "),
    (1, "product_guard_zero", ") = 0 AND "),
    (0, "product_guard_and", " <> 0 AND "),
    (
        1,
        "product_guard_then",
        " <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) ELSE (",
    ),
    (0, "arithmetic_operator", " * "),
    (1, "product_guard_close", ") END"),
];

/// The guarded MySQL Float quotient.
const QUOTIENT_GUARD: &Guard = &[
    (0, "arithmetic_operator", " / "),
    (1, "quotient_guard_and", ") = 0 AND "),
    (
        0,
        "quotient_guard_underflow",
        " <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN ",
    ),
    (0, "quotient_guard_present", " IS NOT NULL AND "),
    (
        1,
        "quotient_guard_zero",
        " = 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED) ELSE (",
    ),
    (0, "arithmetic_operator", " / "),
    (1, "quotient_guard_close", ") END"),
];

/// The two where the statement has an outer JOIN: the failures stand in a factor of 1, so that the
/// operation is NULL for a missing row outside every CASE.
const OUTER_PRODUCT_GUARD: &Guard = &[
    (0, "arithmetic_operator", " * "),
    (1, "product_guard_zero", ") = 0 AND "),
    (0, "product_guard_and", " <> 0 AND "),
    (
        1,
        "product_guard_then",
        " <> 0, CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED), 1) * (",
    ),
    (0, "arithmetic_operator", " * "),
    (1, "product_guard_close", "))"),
];

const OUTER_QUOTIENT_GUARD: &Guard = &[
    (0, "arithmetic_operator", " / "),
    (1, "quotient_guard_and", ") = 0 AND "),
    (
        0,
        "quotient_guard_underflow",
        " <> 0, CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED), IF(",
    ),
    (0, "quotient_guard_present", " IS NOT NULL AND "),
    (
        1,
        "quotient_guard_zero",
        " = 0, CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED), 1)) * (",
    ),
    (0, "arithmetic_operator", " / "),
    (1, "quotient_guard_close", "))"),
];

impl RowBytes<'_> {
    /// Whether the exact `operand` of `value` stands beside a Float, to which the SQL converts it: a
    /// Decimal that is compared, or an Int that is compared or calculated with.
    pub(super) fn read_as_float(&self, value: &SQLOperation, operand: &RowValue) -> bool {
        let number = |value: &RowValue| {
            rows::realization_of(self.ast, value, self.family)
                .tag
                .clone()
        };
        let compared = matches!(value.kind.as_str(), "comparison" | "between")
            || value.original.callee_name() == Some("same_value");
        (match number(operand).as_str() {
            "Decimal" => compared,
            "Int" => compared || value.kind == "arithmetic",
            _ => false,
        }) && value.operands.iter().any(|other| number(other) == "Float")
    }

    /// py: `operation_operand`: a narrow PostgreSQL Int operation computed in bigint
    /// CASTs its first operand; a typed NULL Int arithmetic operand CASTs to the Int
    /// carrier; both independently read from the checked realizations.
    pub(super) fn operand(
        &mut self,
        value: &Arc<SQLOperation>,
        position: usize,
        alias: &str,
    ) -> Check<()> {
        let _frame = crate::frames::enter("operation_operand");
        let start = self.t.offset;
        let whole = RowValue::SQLOperation(value.clone());
        let operand = value.operands.get(position).ok_or("IndexError")?;
        if _null_cast(self.ast, self.family, &whole, position) {
            let reference = sub(value.original.original_ref());
            self.syn("null_cast_open", &reference, "CAST(")?;
            self.scalar(operand, alias)?;
            let close = match value.realization.tag.as_str() {
                "Decimal" if self.pg() => " AS pg_catalog.numeric)".to_owned(),
                "Decimal" => " AS DECIMAL)".to_owned(),
                tag => {
                    let int = ["Bool", "Duration"].contains(&tag);
                    let tag = if int { "Int" } else { tag };
                    let physical = parameters::physical(self.family, tag).ok_or("KeyError")?;
                    parameters::anchor_suffix(physical, None).map_err(|_| "ValueError")?
                }
            };
            self.syn("null_cast_close", &reference, &close)?;
            self.span("null_cast", &reference, start);
            return Ok(());
        }
        if self.read_as_float(value, operand) {
            return self.floated(value, operand, alias);
        }
        self.unfloated(value, position, alias)
    }

    fn floated(&mut self, value: &Arc<SQLOperation>, operand: &RowValue, alias: &str) -> Check<()> {
        let start = self.t.offset;
        let close = if self.pg() {
            " AS pg_catalog.float8)"
        } else {
            " AS DOUBLE)"
        };
        let reference = sub(value.original.original_ref());
        self.syn("cast_open", &reference, "CAST(")?;
        self.scalar(operand, alias)?;
        self.syn("cast_close", &reference, close)?;
        self.span("cast", &reference, start);
        Ok(())
    }

    /// `operand` for one that stands beside no Float.
    fn unfloated(&mut self, value: &Arc<SQLOperation>, position: usize, alias: &str) -> Check<()> {
        let start = self.t.offset;
        let whole = RowValue::SQLOperation(value.clone());
        let operand = value.operands.get(position).ok_or("IndexError")?;
        if let Some(inner) = decimals::bare(self.ast, self.family, value, operand) {
            return self.operation(inner, alias, start, ZeroTest::Plain);
        }
        if position != 0 || !_int8_widened(self.ast, self.family, &whole) {
            return self.civil_operand(value, position, alias);
        }
        let reference = sub(value.original.original_ref());
        if self.family == "mysql" {
            self.syn("cast_open", &reference, "CAST(")?;
            self.scalar(operand, alias)?;
            self.syn("cast_close", &reference, " AS SIGNED)")?;
            self.span("cast", &reference, start);
            return Ok(());
        }
        self.syn("int8_widen_open", &reference, "CAST(")?;
        self.scalar(operand, alias)?;
        self.syn("int8_widen_close", &reference, " AS pg_catalog.int8)")?;
        self.span("int8_widen", &reference, start);
        Ok(())
    }

    /// The SQL of an operator or a call over a time or a `Duration`; false for any other.
    pub(super) fn duration(&mut self, value: &SQLOperation, alias: &str) -> Check<bool> {
        let (ast, bound) = (self.ast, self.parameterized || self.slotted);
        let settled = |operand: &RowValue| {
            !rows::holds_placeholder(operand)
                && !(bound && rows::reads_computed_column(ast, operand))
        };
        let placed = value.operands.iter().any(rows::holds_placeholder);
        let converts = value.kind == "scalar_call"
            && matches!(value.original.callee_name(), Some("local" | "instant"));
        let written = if converts {
            let again = self.guarded && !placed;
            let text = zones::written(ast, self.family, value, again, self.bare);
            Some(text.ok_or("time zone")?)
        } else if self.pg() {
            durations::written(ast, value, &settled)
        } else {
            durations::mysql_written(ast, value, &settled, self.bare)
        };
        let Some(text) = written else {
            return Ok(false);
        };
        let reference = sub(value.original.original_ref());
        let roles = match value.kind.as_str() {
            "arithmetic" => ["binary_open", "arithmetic_operator", "binary_close"],
            _ => [
                "scalar_call_open",
                "scalar_call_separator",
                "scalar_call_close",
            ],
        };
        let guarded = self.guarded;
        let mut repeats = value.repeats.iter();
        let mut read = Vec::new();
        for (index, (text, at)) in fractions::parts(&text).into_iter().enumerate() {
            let role = match (index, at) {
                (_, None) => roles[2],
                (0, _) => roles[0],
                _ => roles[1],
            };
            // MySQL reads `local(i, "UTC")` as `i`.
            if !text.is_empty() {
                self.syn(role, &reference, text)?;
            }
            let Some(at) = at else {
                continue;
            };
            let mut operand = value.operands.get(at).ok_or("IndexError")?;
            let before = read.contains(&at);
            read.push(at);
            if before && placed {
                operand = repeats.next().ok_or("operand repeat")?;
            }
            self.guarded = guarded || before;
            let tag = rows::realization_of(ast, operand, self.family).tag.clone();
            if !matches!(operand, RowValue::SQLNull(_)) && tag != "Text" {
                self.scalar(operand, alias)?;
                continue;
            }
            let start = self.t.offset;
            let close = match (self.pg(), tag.as_str()) {
                (true, "Timestamp" | "Text") => " AS pg_catalog.timestamp)",
                (true, "Instant") => " AS pg_catalog.timestamptz)",
                (true, "Date") => " AS pg_catalog.date)",
                (true, _) => " AS pg_catalog.int8)",
                (false, "Timestamp" | "Instant" | "Text") => " AS DATETIME(6))",
                (false, "Date") => " AS DATE)",
                (false, _) => " AS SIGNED)",
            };
            self.syn("null_cast_open", &reference, "CAST(")?;
            self.scalar(operand, alias)?;
            self.syn("null_cast_close", &reference, close)?;
            self.span("null_cast", &reference, start);
        }
        self.guarded = guarded;
        Ok(true)
    }

    /// What stands between the CAST and the call of a `sum`.
    pub(super) fn total_guard(
        &self,
        function: &str,
        column: &rows::StageColumn,
    ) -> (String, String) {
        let kind = column
            .realization
            .as_deref()
            .map(|result| result.tag.as_str());
        if function == "sum" && kind == Some("Duration") {
            durations::total_guard()
        } else {
            Default::default()
        }
    }

    /// An operand of a test: MySQL compares a `Date` beside a `Timestamp` as a DATETIME(6).
    fn civil_operand(
        &mut self,
        value: &Arc<SQLOperation>,
        position: usize,
        alias: &str,
    ) -> Check<()> {
        let operand = value.operands.get(position).ok_or("IndexError")?;
        if !_civil_cast(self.ast, self.family, value, position) {
            return self.column_apart(value, position, alias);
        }
        let start = self.t.offset;
        let reference = sub(value.original.original_ref());
        self.syn("cast_open", &reference, "CAST(")?;
        self.scalar(operand, alias)?;
        self.syn("cast_close", &reference, " AS DATETIME(6))")?;
        self.span("cast", &reference, start);
        Ok(())
    }

    /// Whether an equality must compare canonical zeros, of its constants too, which can be
    /// `-0.0`: a MySQL Float one that reads a row, over kept rows; in a test also where it reads
    /// the row that the test is for, or two of its operands read rows; and where two do and one
    /// of them reads another relation.
    pub(super) fn zeroed(&self, value: &SQLOperation) -> bool {
        let [first, rest @ ..] = value.operands.as_slice() else {
            return false;
        };
        let read = |operand: &RowValue| {
            (rows::value_nodes(operand).iter()).any(|n| matches!(n, RowValue::SQLBlockRead(_)))
        };
        let pair = _reads_row(first) && rest.iter().any(_reads_row);
        value.operands.iter().any(|operand| self.float(operand))
            && value.operands.iter().any(_reads_row)
            && (self.kept_here
                || value.operands.iter().any(|operand| self.crosses(operand))
                || pair && (self.tested.is_some() || value.operands.iter().any(read)))
    }

    /// Whether a range must hold canonical zeros. One of one value finds the rows of a table by that
    /// value, and those of a kept one by a value between two of its columns. One of a source
    /// table's rows needs two constants for that.
    fn zeroed_range(&self, value: &SQLOperation) -> bool {
        let operands = &value.operands;
        let ("between", [_, low, high]) = (value.kind.as_str(), operands.as_slice()) else {
            return false;
        };
        let band = _reads_row(low) || _reads_row(high);
        operands.iter().any(|operand| self.float(operand))
            && operands.iter().any(_reads_row)
            && (self.kept_here
                || (self.kept_outside || !band)
                    && operands.iter().any(|operand| self.crosses(operand)))
    }

    /// Whether a value in the test of a relation read does not stay within that relation's row.
    pub(super) fn crosses(&self, value: &RowValue) -> bool {
        let Some(tested) = &self.tested else {
            return false;
        };
        rows::value_nodes(value).iter().any(|node| match node {
            RowValue::SQLBlockRead(_) | RowValue::SQLCapturedReference(_) => true,
            RowValue::SQLStageReference(field) => match (tested, &field.scope) {
                (Tested::Body, _) => false,
                (Tested::Read(own), Some(scope)) => scope.name != own.name,
                (Tested::Read(_), None) => true,
            },
            _ => false,
        })
    }

    /// Whether MySQL compares this value as a Float.
    pub(super) fn float(&self, value: &RowValue) -> bool {
        self.family == "mysql" && rows::realization_of(self.ast, value, "mysql").tag == "Float"
    }

    /// The canonical zero of an operand of `subject`.
    pub(super) fn zero(&mut self, zeroed: bool, subject: &RenderSubject) -> Check<()> {
        if zeroed {
            self.syn("float_comparison_zero", subject, " + 0e0")?;
        }
        Ok(())
    }

    /// An operand without a cast: of a MySQL equality of two columns that the server would misread
    /// once it pushes it into their relation, the column that an outer JOIN there may leave out
    /// stands in a COALESCE.
    fn column_apart(
        &mut self,
        value: &Arc<SQLOperation>,
        position: usize,
        alias: &str,
    ) -> Check<()> {
        let operand = value.operands.get(position).ok_or("IndexError")?;
        let reference = sub(value.original.original_ref());
        let start = self.t.offset;
        // A column of one value beside a Decimal stands in one too: MySQL would cut its digits.
        if self.pushed.get(value) == Some(&position) {
            self.syn("equality_coalesce_open", &reference, "COALESCE(")?;
            self.scalar(operand, alias)?;
            self.syn("equality_coalesce_close", &reference, ")")?;
            self.span("equality_coalesce", &reference, start);
        } else if self.single.get(value) == Some(&position) {
            self.syn("constant_coalesce_open", &reference, "COALESCE(")?;
            self.scalar(operand, alias)?;
            self.syn("constant_coalesce_close", &reference, ")")?;
            self.span("constant_coalesce", &reference, start);
        } else {
            self.plain = self.takes_collation(value, position);
            let column = matches!(
                operand,
                RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_)
            );
            let tag = &rows::realization_of(self.ast, operand, self.family).tag;
            let of = [
                "Int",
                "Decimal",
                "Date",
                "Timestamp",
                "Instant",
                "Text",
                "UUID",
                "Bool",
            ];
            let of = of.contains(&&**tag);
            let kinds = ["comparison", "between", "membership"];
            let compared = column && kinds.contains(&value.kind.as_str());
            let hidden = self.lookup_key(compared && of, &reference, &mut |r| {
                r.scalar(operand, alias)
            })?;
            let range = value.kind == "comparison"
                && matches!(
                    value.original.operator(self.ast),
                    Some("<" | "<=" | ">" | ">=")
                );
            if compared
                && *self.hides.entry(value.clone()).or_insert(hidden) != hidden
                && !(range && position == 1 && !hidden)
            {
                // A correlated equality can protect the outer Int from
                // substitution while the inner column still uses its index.
                // Read the scopes and operands independently of lookup selection.
                if position == 1
                    && value.kind == "comparison"
                    && value.original.operator(self.ast) == Some("==")
                    && let [a, b] = value.operands.as_slice()
                    && [a, b].iter().all(|side| {
                        let kind = if self.crosses(side) {
                            "join_port"
                        } else {
                            "source_port"
                        };
                        matches!(side,
                        RowValue::SQLStageReference(read) if read.realization.tag == "Int"
                            && read.column.terminal.kind() == kind)
                    })
                    && self.crosses(a) != hidden
                    && self.crosses(b) == hidden
                {
                    return Ok(());
                }
                return Err("ValueError: a comparison hides one of its columns");
            }
        }
        Ok(())
    }

    /// A key that may stand in a COALESCE: MySQL answers that from no index and compares the same
    /// value, so either text is right, and nothing here asks which is faster. Whether it does.
    pub(super) fn lookup_key(
        &mut self,
        admitted: bool,
        subject: &RenderSubject,
        read: &mut dyn FnMut(&mut Self) -> Check<()>,
    ) -> Check<bool> {
        let hidden = admitted && self.family == "mysql" && self.t.peek() == Some("lookup_key_open");
        if hidden {
            self.syn("lookup_key_open", subject, "COALESCE(")?;
        }
        read(self)?;
        if hidden {
            self.syn("lookup_key_close", subject, ")")?;
        }
        Ok(hidden)
    }

    /// The condition of an ON, a WHERE or a test. Inside an outer JOIN a MySQL semijoin or antijoin
    /// gives wrong rows, and MySQL makes one of each existence or membership test that is a
    /// conjunct of the condition once each NOT is pushed in. Beside the semijoin of a test
    /// that reads no outer row, the other semijoins lose their conditions. In SQL that MySQL may
    /// run again for each outer row, an antijoin beside a semijoin repeats and loses rows. One over
    /// rows that MySQL keeps for each tested row can read those of another (`keeps_rows_of_each`).
    pub(super) fn condition(&mut self, value: &RowValue, alias: &str, of: Of) -> Check<()> {
        if self.family == "mysql" {
            let outer = self.outer && of != Of::Test;
            for (read, _, compared) in compared_tests(self.ast, value, of) {
                if outer || compared {
                    self.compared.push(read);
                }
            }
        }
        let answer = std::mem::replace(&mut self.answer, Kept::True);
        self.scalar(value, alias)?;
        self.answer = answer;
        Ok(())
    }

    /// A value: AND and OR keep a row for the answers that their own place does, NOT for the
    /// opposite, and no other value tells its reader which.
    pub(super) fn scalar(&mut self, value: &RowValue, alias: &str) -> Check<()> {
        let _frame = crate::frames::enter("scalar");
        let answer = self.answer;
        let test = match value {
            RowValue::SQLOperation(operation)
                if self.in_order && !self.zeroed(operation) && !self.zeroed_range(operation) =>
            {
                _zero_test(self.ast, answer, operation)
            }
            _ => ZeroTest::Plain,
        };
        let test = match value {
            RowValue::SQLOperation(operation) if test == ZeroTest::Plain => {
                self.listed(answer, operation)?
            }
            _ => test,
        };
        self.answer = match value {
            RowValue::SQLOperation(operation) => match operation.kind.as_str() {
                "logical" => answer,
                "not" => answer.negated(),
                _ => Kept::Any,
            },
            _ => Kept::Any,
        };
        if let RowValue::SQLOperation(op) = value
            && let Some((field, fault)) = self.guards.partitions.get(op).cloned()
        {
            let subject = sub(op.original.original_ref());
            self.syn("partition_guard_open", &subject, "CASE WHEN ")?;
            self.scalar(&field, alias)?;
            use crate::_project::project_sql_emission_first::PartitionFault;
            let then = match fault {
                PartitionFault::Divisor { offset } => {
                    if offset > 0 {
                        self.syn(
                            "partition_guard_high",
                            &subject,
                            &format!(" > {} OR ", i64::MAX - offset),
                        )?;
                        self.scalar(&field, alias)?;
                    }
                    format!(" = {} THEN TRUE ELSE ", -offset)
                }
                PartitionFault::Product { low, high } => {
                    format!(" NOT BETWEEN {low} AND {high} THEN TRUE ELSE ")
                }
            };
            self.syn("partition_guard_then", &subject, &then)?;
            self.tested_scalar(value, alias, test)?;
            self.syn("partition_guard_close", &subject, " END")?;
        } else {
            self.tested_scalar(value, alias, test)?;
        }
        self.answer = answer;
        Ok(())
    }

    /// The form without a CAST of a MySQL equality of a column and a value with a `?` that share no
    /// exact type, where the place keeps a row for its `answer`: IN of the value and NULL. A test of a
    /// DATETIME column has that of `rows::time_test`.
    fn listed(&self, answer: Kept, value: &SQLOperation) -> Check<ZeroTest> {
        if let Some(test) = text_test(self.ast, &self.listed, value, answer) {
            return Ok(test);
        }
        let test = rows::time_test(self.ast, value, answer);
        let apart = self.pushed.contains_key(value) || self.single.contains_key(value);
        if test != ZeroTest::Plain && !(apart && test == ZeroTest::Twice) {
            return Ok(test);
        }
        let unequal = match value.kind.as_str() {
            "comparison" => match value.original.operator(self.ast) {
                Some("==") => false,
                Some("!=") => true,
                _ => return Ok(ZeroTest::Plain),
            },
            "membership" => value.original.negated(self.ast),
            _ => return Ok(ZeroTest::Plain),
        };
        let kept = if unequal { Kept::False } else { Kept::True };
        let [left, right] = value.operands.as_slice() else {
            return Ok(ZeroTest::Plain);
        };
        if self.family != "mysql" || answer != kept {
            return Ok(ZeroTest::Plain);
        }
        let sides = [left, right].map(|side| zero_operand(self.ast, side));
        let casts = self.equality_operands(value)?;
        Ok(match sides {
            [Operand::Field, Operand::Slot] if casts[0].is_some() => {
                ZeroTest::Listed { reversed: false }
            }
            [Operand::Slot, Operand::Field] if casts[1].is_some() => {
                ZeroTest::Listed { reversed: true }
            }
            _ => ZeroTest::Plain,
        })
    }

    /// An equality of the sides 0 and 1, which `read` reads, as `test` says.
    pub(super) fn float_equality(
        &mut self,
        test: ZeroTest,
        operator: &str,
        role: &str,
        subject: &RenderSubject,
        mut read: impl FnMut(&mut Self, usize) -> Check<()>,
    ) -> Check<()> {
        let unequal = operator == "!=";
        let equal = match operator {
            "!=" => " <> ",
            "same_value" => " <=> ",
            _ => " = ",
        };
        match test {
            ZeroTest::Listed { reversed } => {
                read(self, usize::from(reversed))?;
                self.syn(role, subject, if unequal { " NOT IN (" } else { " IN (" })?;
                read(self, usize::from(!reversed))?;
                return self.syn("float_comparison_null", subject, ", NULL)");
            }
            ZeroTest::Twice => return Err("ValueError: a test of two times"),
            ZeroTest::Bounds | ZeroTest::Join => {
                let (low, joined, high) = if unequal {
                    (" < ", " OR ", " > ")
                } else {
                    (" >= ", " AND ", " <= ")
                };
                read(self, 0)?;
                self.syn(role, subject, low)?;
                read(self, 1)?;
                self.syn("float_comparison_bound", subject, joined)?;
                read(self, 0)?;
                self.syn(role, subject, high)?;
                read(self, 1)?;
                if test == ZeroTest::Bounds {
                    return Ok(());
                }
                self.syn("float_comparison_bound", subject, joined)?;
            }
            ZeroTest::Plain | ZeroTest::Zeros => {}
        }
        for side in 0..2 {
            if side == 1 {
                self.syn(role, subject, equal)?;
            }
            read(self, side)?;
            self.zero(test != ZeroTest::Plain, subject)?;
        }
        Ok(())
    }

    fn tested_scalar(&mut self, value: &RowValue, alias: &str, test: ZeroTest) -> Check<()> {
        let start = self.t.offset;
        let read = value_id(value);
        let tests = self
            .guards
            .values
            .get(&read)
            .or_else(|| self.guards.columns.get(&read));
        let tests = tests.filter(|_| !self.testing).cloned();
        match value {
            RowValue::SQLListOperation(v) if self.bare => {
                self.syn("kept_else", &sub(v.original.original_ref()), "NULL")
            }
            RowValue::SQLBlockRead(v) if self.bare => {
                self.syn("kept_else", &sub(v.original.original_ref()), "NULL")
            }
            RowValue::SQLListOperation(v) => self.list_operation(v, alias, start),
            RowValue::SQLBlockRead(v) if matches!(v.kind.as_str(), "in" | "not_in") => {
                self.block_membership(v, alias, start)
            }
            RowValue::SQLBlockRead(v) => self.block_read(v, alias, start),
            RowValue::SQLCapturedReference(v) => {
                let reference = sub(v.original.original_ref());
                let char = (v.column.char_source()).filter(|_| !std::mem::take(&mut self.whole));
                let tests = self.guards.checked.get(&(value_id(value), 0)).cloned();
                self.kept_case(tests.as_ref(), alias, &reference, |r| {
                    r.char_open(char, &reference)?;
                    r.ident("capture_scope", &sub(&v.capture.r#ref()), &v.scope.name)?;
                    r.syn("capture_qualifier", &reference, ".")?;
                    let name = r.read_name(value, &v.column);
                    r.ident("capture_column", &sub(&v.column.terminal), &name)?;
                    r.char_close(char, &reference)
                })?;
                self.span("capture", &reference, start);
                Ok(())
            }
            RowValue::SQLStageReference(v) => {
                let reference = sub(v.original.original_ref());
                self.kept_case(tests.as_ref(), alias, &reference, |r| {
                    r.stage_read(v, alias)
                })
            }
            RowValue::SQLParameterRead(v) => self.parameter_read(v),
            RowValue::SQLOperation(v) => {
                let Some(tests) = tests else {
                    return self.converted(v, alias, start, test);
                };
                let reference = sub(v.original.original_ref());
                self.kept_case(Some(&tests), alias, &reference, |r| {
                    let start = r.t.offset;
                    r.converted(v, alias, start, test)
                })
            }
            RowValue::SQLNull(v) => self.constant(&Chain::SQLNull(v.clone())),
            RowValue::SQLAnchor(v) => self.constant(&Chain::SQLAnchor(v.clone())),
            RowValue::SQLUnary(v) => self.constant(&Chain::SQLUnary(v.clone())),
        }
    }

    /// One column of a stage.
    fn stage_read(&mut self, v: &Arc<rows::SQLStageReference>, alias: &str) -> Check<()> {
        let start = self.t.offset;
        match &v.column.mean {
            Some(averaged) => {
                let text = fractions::carried_text(self.family, averaged);
                let reference = sub(v.original.original_ref());
                for (text, at) in fractions::parts(&text.ok_or("carried average")?) {
                    self.syn("decimal_recipe_text", &reference, text)?;
                    if at.is_some() {
                        self.column_read(v, alias)?;
                    }
                }
                self.span("decimal_recipe", &reference, start);
                Ok(())
            }
            None => self.column_read(v, alias),
        }
    }

    /// One operation, a Decimal one in its own type.
    fn converted(
        &mut self,
        value: &Arc<SQLOperation>,
        alias: &str,
        start: i64,
        test: ZeroTest,
    ) -> Check<()> {
        match decimals::conversion(self.ast, self.family, value) {
            // PostgreSQL computes a value that fits its type without the CAST: `types`.
            Some((_, false))
                if self.pg()
                    && value.kind != "cast"
                    && self.t.peek() != Some("decimal_cast_open") =>
            {
                self.untyped.insert(value.clone());
                self.operation(value, alias, start, ZeroTest::Plain)
            }
            Some(digits) => self.decimal(value, digits, alias, start),
            None => self.operation(value, alias, start, test),
        }
    }

    /// One side of a MySQL equality of two exact numbers, under the CAST of `decimals::equality`.
    pub(super) fn equality_side(
        &mut self,
        digits: Option<decimals::Digits>,
        reference: &RenderSubject,
        side: impl FnOnce(&mut Self) -> Check<()>,
    ) -> Check<()> {
        let Some((precision, scale)) = digits else {
            return side(self);
        };
        let start = self.t.offset;
        self.syn("cast_open", reference, "CAST(")?;
        side(self)?;
        let close = format!(" AS DECIMAL({precision},{scale}))");
        self.syn("cast_close", reference, &close)?;
        self.span("cast", reference, start);
        Ok(())
    }

    pub(super) fn equality_operands(
        &self,
        value: &SQLOperation,
    ) -> Check<Vec<Option<decimals::Digits>>> {
        equality_casts(self.ast, self.family, value)
    }

    /// A Decimal operation in its own type. MySQL's CAST clamps, so one that may not fit goes
    /// through JSON_VALUE, which fails.
    fn decimal(
        &mut self,
        value: &Arc<SQLOperation>,
        ((precision, scale), passes): (decimals::Digits, bool),
        alias: &str,
        start: i64,
    ) -> Check<()> {
        let reference = sub(value.original.original_ref());
        let guarded = passes && !self.pg() && !self.bare;
        if guarded {
            self.syn("decimal_guard_open", &reference, "JSON_VALUE(CAST(")?;
        } else {
            self.syn("decimal_cast_open", &reference, "CAST(")?;
        }
        self.operation(value, alias, self.t.offset, ZeroTest::Plain)?;
        if guarded {
            let close = format!(
                " AS JSON), _utf8mb4'$' RETURNING DECIMAL({precision},{scale}) ERROR ON ERROR)"
            );
            self.syn("decimal_guard_close", &reference, &close)?;
        } else {
            let target = if self.pg() {
                format!(" AS pg_catalog.numeric({precision}, {scale}))")
            } else {
                let zero = if self.bare { " * 0" } else { "" };
                format!("{zero} AS DECIMAL({precision},{scale}))")
            };
            self.syn("decimal_cast_close", &reference, &target)?;
        }
        self.span("decimal", &reference, start);
        Ok(())
    }

    /// MySQL's `sum` of a Decimal that may pass its type, through JSON_VALUE as `decimal` is.
    pub(super) fn decimal_total(
        &mut self,
        (precision, scale): decimals::Digits,
        reference: &RenderSubject,
        total: impl FnOnce(&mut Self) -> Check<()>,
    ) -> Check<()> {
        let close = format!(
            " AS JSON), _utf8mb4'$' RETURNING DECIMAL({precision},{scale}) ERROR ON ERROR)"
        );
        self.guarded_total(("JSON_VALUE(CAST(", &close), reference, total)
    }

    /// A total between the two texts of its guard.
    pub(super) fn guarded_total(
        &mut self,
        (open, close): (&str, &str),
        reference: &RenderSubject,
        total: impl FnOnce(&mut Self) -> Check<()>,
    ) -> Check<()> {
        self.syn("decimal_guard_open", reference, open)?;
        total(self)?;
        self.syn("decimal_guard_close", reference, close)
    }

    fn list_operation(&mut self, value: &SQLListOperation, alias: &str, start: i64) -> Check<()> {
        let reference = sub(value.original.original_ref());
        let read = &value.read;
        let port = sub(&value.port);
        let scope = read.scope.as_ref().map_or(alias, |s| s.name.as_str());
        let count = |r: &mut Self| -> Check<()> {
            r.ident("list_scope", &port, scope)?;
            r.syn("qualifier", &reference, ".")?;
            r.ident("list_count", &port, &read.count)
        };
        let operation = value.operation.as_str();
        if operation == "len" {
            count(self)?;
            self.span("list_operation", &reference, start);
            return Ok(());
        }
        self.syn("list_open", &reference, "CASE WHEN ")?;
        count(self)?;
        self.syn("list_present", &reference, " IS NULL THEN NULL ELSE ")?;
        if operation == "sum" {
            self.syn(
                "list_sum_open",
                &reference,
                "COALESCE((SELECT CAST(SUM(CAST(",
            )?;
            self.scalar(value.operands.first().ok_or("IndexError")?, alias)?;
            self.syn(
                "list_sum_cast",
                &reference,
                " AS pg_catalog.int8)) AS pg_catalog.int8)",
            )?;
        } else {
            self.syn("list_any_open", &reference, "EXISTS (SELECT 1")?;
        }
        self.syn("list_rows_open", &reference, " FROM ROWS FROM (")?;
        for (index, array) in read.arrays.iter().enumerate() {
            if index > 0 {
                self.syn("separator", &reference, ", ")?;
            }
            self.syn("list_function", &reference, "pg_catalog.unnest(")?;
            self.ident("list_scope", &port, scope)?;
            self.syn("qualifier", &reference, ".")?;
            self.ident("list_array", &port, array)?;
            self.syn("list_function_close", &reference, ")")?;
        }
        self.syn("list_alias", &reference, ") AS ")?;
        let symbol = value.symbol.as_ref().ok_or("AttributeError: symbol")?;
        self.ident("list_rows_scope", &reference, &symbol.name)?;
        self.syn("list_columns_open", &reference, " (")?;
        let group = _original_collect(&read.group).ok_or("ValueError: list operation group")?;
        // `child_refs` reads the Collect on either path (the compiled lowering's lists).
        let children = group.collect.child_refs();
        for index in 0..read.arrays.len() {
            if index > 0 {
                self.syn("separator", &reference, ", ")?;
            }
            let child = children.get(index).ok_or("IndexError")?;
            self.ident("list_column", &sub(child), &format!("c{index}"))?;
        }
        self.syn("list_columns_close", &reference, ")")?;
        let test = if operation == "any" {
            Some(value.operands.first().ok_or("IndexError")?)
        } else if value.operands.len() == 2 {
            Some(&value.operands[1])
        } else {
            None
        };
        if let Some(test) = test {
            self.syn("list_where", &reference, " WHERE ")?;
            self.scalar(test, alias)?;
        }
        let close = if operation == "sum" {
            "), 0) END"
        } else {
            ") END"
        };
        self.syn("list_close", &reference, close)?;
        self.span("list_operation", &reference, start);
        Ok(())
    }

    pub(super) fn parameter_read(&mut self, value: &SQLParameterRead) -> Check<()> {
        let plain = std::mem::take(&mut self.plain);
        let start = self.t.offset;
        let reference = sub(value.original.r#ref());
        // `value.original.parameter.tag`: a plan parameter read or a window argument.
        let tag = match &value.original {
            Original::Expression(E::ProjectSQLParameterRead(read)) => {
                read.parameter.tag.clone()
            }
            Original::Compiled(
                pietto_plan::_project::project_sql_plan_expressions::CompiledPlanValue::CompiledParameterRead(read),
            ) => read.parameter.tag.clone(),
            Original::WindowArgument(argument) => argument
                .parameter
                .as_ref()
                .ok_or("AttributeError: parameter")?
                .tag
                .clone(),
            Original::Count(read) => read.parameter.tag.clone(),
            _ => return Err("AttributeError: parameter"),
        };
        let opening = if self.family == "mysql" && tag == "UUID" {
            "UUID_TO_BIN("
        } else {
            "CAST("
        };
        self.syn("anchor_open", &reference, opening)?;
        self.slot(value.r#use.server_index, &tag, &reference)?;
        let storage = &value.realization.storage;
        let decimal = storage
            .get("precision")
            .and_then(rows::int_of)
            .zip(storage.get("scale").and_then(rows::int_of));
        let mut suffix =
            parameters::anchor_suffix(&value.physical_type, decimal).map_err(|_| "ValueError")?;
        if plain && value.physical_type == "pg_text" {
            suffix = " AS pg_catalog.text)".to_owned();
        }
        self.syn("anchor_close", &reference, &suffix)?;
        self.span("anchor", &reference, start);
        Ok(())
    }

    /// A placeholder, or the NULL that stands for it in a guard's second value.
    fn slot(&mut self, server_index: i64, tag: &str, subject: &RenderSubject) -> Check<()> {
        if self.bare {
            return self.syn("kept_else", subject, "NULL");
        }
        let text = if self.pg() {
            format!("${server_index}")
        } else {
            "?".to_owned()
        };
        (self.t.take("parameter", tag, subject, Some(&text), false)).map(|_| ())
    }

    fn constant(&mut self, value: &Chain) -> Check<()> {
        let ast = self.ast;
        let plain = std::mem::take(&mut self.plain);
        let nodes = parameters::value_nodes(value);
        let (leaf, wrappers) = nodes.split_last().ok_or("IndexError")?;
        // The renderer's role: the tag, "" for an untagged leaf (Python's None; a compiled NULL).
        let tag = parameters::tag_of(ast, leaf.original()).unwrap_or_default();
        let mut opened = Vec::new();
        for (index, node) in wrappers.iter().enumerate() {
            opened.push((node, self.t.offset));
            let reference = sub(node.original().r#ref());
            if let ValueNode::SQLUnary(_) = node {
                let operator = node
                    .original()
                    .operator(ast)
                    .ok_or("AttributeError: operator")?;
                let literal = !matches!(nodes[index + 1], ValueNode::SQLUnary(_));
                let open = parameters::sign_open(self.family, tag, operator, literal);
                self.syn("unary_open", &reference, open)?;
            } else {
                let bytes = matches!(node, ValueNode::SQLAnchor(anchor)
                    if anchor.physical_type == "my_uuid_bytes");
                let open = if bytes { "UUID_TO_BIN(" } else { "CAST(" };
                self.syn("anchor_open", &reference, open)?;
            }
        }
        match leaf {
            ValueNode::SQLParameter(parameter) => {
                self.slot(parameter.r#use.server_index, tag, &sub(&parameter.site))?;
            }
            ValueNode::SQLNull(null) => {
                let token = parameters::literal_token(ast, leaf, self.family);
                self.t
                    .take("literal", tag, &sub(&null.site), Some(&token), false)?;
            }
            ValueNode::SQLLiteral(literal) => {
                let token = parameters::literal_token(ast, leaf, self.family);
                self.t
                    .take("literal", tag, &sub(&literal.site), Some(&token), false)?;
            }
            _ => return Err("AttributeError: site"),
        }
        for (node, start) in opened.into_iter().rev() {
            let reference = sub(node.original().r#ref());
            match node {
                ValueNode::SQLUnary(_) => {
                    self.syn("unary_close", &reference, ")")?;
                    self.span("unary", &reference, start);
                }
                ValueNode::SQLAnchor(anchor) => {
                    let suffix = if let Some(of) = &anchor.label
                        && self.pg()
                    {
                        let named = parameters::enum_type(&of.storage).ok_or("enum type")?;
                        format!(" AS {named})")
                    } else if plain && anchor.physical_type == "pg_text" {
                        " AS pg_catalog.text)".to_owned()
                    } else if tag == "Decimal" {
                        decimals::leaf_close(self.family, leaf).ok_or("ValueError")?
                    } else {
                        parameters::anchor_suffix(&anchor.physical_type, None)
                            .map_err(|_| "ValueError")?
                    };
                    self.syn("anchor_close", &reference, &suffix)?;
                    self.span("anchor", &reference, start);
                }
                _ => return Err("AttributeError: physical_type"),
            }
        }
        Ok(())
    }

    /// The name of the column that `value` reads, of the `bare` one in a guard's second value.
    fn read_name(&self, value: &RowValue, column: &rows::StageColumn) -> String {
        let bare = self.guards.bare_reads.get(&value_id(value));
        bare.filter(|_| self.bare).unwrap_or(&column.name).clone()
    }

    /// One column of this body's scan, as it stands there.
    pub(super) fn column_read(
        &mut self,
        read: &Arc<rows::SQLStageReference>,
        alias: &str,
    ) -> Check<()> {
        let start = self.t.offset;
        let reference = sub(read.original.original_ref());
        let scope = read.scope.as_ref().map_or(alias, |s| s.name.as_str());
        let char = (read.column.char_source()).filter(|_| !std::mem::take(&mut self.whole));
        let value = RowValue::SQLStageReference(read.clone());
        let tests = self.guards.checked.get(&(value_id(&value), 0)).cloned();
        self.kept_case(tests.as_ref(), alias, &reference, |r| {
            r.char_open(char, &reference)?;
            r.ident("value_scope", &sub(&read.port), scope)?;
            r.syn("value_qualifier", &reference, ".")?;
            let name = r.read_name(&value, &read.column);
            r.ident("value_column", &sub(&read.column.terminal), &name)?;
            r.char_close(char, &reference)
        })?;
        self.span("reference", &reference, start);
        Ok(())
    }

    fn operation(
        &mut self,
        value: &Arc<SQLOperation>,
        alias: &str,
        start: i64,
        test: ZeroTest,
    ) -> Check<()> {
        let ast = self.ast;
        let pg = self.pg();
        let reference = sub(value.original.original_ref());
        if let Some((text, values, averages)) = fractions::written(ast, self.family, value)? {
            let text = if self.bare {
                let zeros = (0..values.len()).map(|at| fractions::mark(at) + " * 0");
                format!("({})", zeros.collect::<Vec<_>>().join(" + "))
            } else {
                text
            };
            for (text, at) in fractions::parts(&text) {
                if !text.is_empty() {
                    self.syn("decimal_recipe_text", &reference, text)?;
                }
                match (at, values.first()) {
                    (Some(0), Some(RowValue::SQLStageReference(column))) if averages => {
                        self.column_read(column, alias)?;
                    }
                    (Some(at), _) => self.scalar(values.get(at).ok_or("IndexError")?, alias)?,
                    (None, _) => {}
                }
            }
            self.span("decimal_recipe", &reference, start);
            return Ok(());
        }
        let operands = &value.operands;
        let at = |i: usize| operands.get(i).ok_or("IndexError");
        let tag = value.realization.tag.as_str();
        match value.kind.as_str() {
            "sign" => {
                let operator = value.original.operator(ast).ok_or("AttributeError")?;
                if !matches!(operator, "+" | "-") {
                    return Err("ValueError: unary operator");
                }
                let open = parameters::sign_open(self.family, tag, operator, false);
                self.syn("unary_open", &reference, open)?;
                self.operand(value, 0, alias)?;
                let close = self.of_zero(tag == "Int");
                self.syn("unary_close", &reference, close)?;
                self.span("unary", &reference, start);
                return Ok(());
            }
            "not" => {
                self.syn("not_open", &reference, "(NOT ")?;
                self.scalar(at(0)?, alias)?;
                self.syn("not_close", &reference, ")")?;
                self.span("not", &reference, start);
                return Ok(());
            }
            "null_test" => {
                let negated = value.original.negated(ast);
                let by_row = self.guards.nulls.contains(&value_id(at(0)?));
                let turned = by_row && negated;
                let tested = at(0)?;
                let length = by_row
                    && matches!(
                        &*rows::realization_of(ast, tested, self.family).tag,
                        "Text" | "Enum"
                    );
                let open = match (turned, length) {
                    (true, true) => "(NOT (LENGTH(",
                    (true, false) => "(NOT (",
                    (false, true) => "(LENGTH(",
                    (false, false) => "(",
                };
                self.syn("is_null_open", &reference, open)?;
                self.whole = rows::whole_time(ast, value, 0, false);
                self.scalar(at(0)?, alias)?;
                self.whole = false;
                let test = match (by_row, negated) {
                    (true, _) if length => ") <=> NULL",
                    (true, _) => " <=> NULL",
                    (false, true) => " IS NOT NULL",
                    (false, false) => " IS NULL",
                };
                self.syn("is_null_test", &reference, test)?;
                self.syn("is_null_close", &reference, if turned { "))" } else { ")" })?;
                self.span("is_null", &reference, start);
                return Ok(());
            }
            "between"
                if self.guards.ranges.contains(value)
                    && (rows::paired_middle(at(0)?) || splits(ast, self.family, value)) =>
            {
                let split = splits(ast, self.family, value);
                let zeroed = self.zeroed_range(value);
                let casts = self.equality_operands(value)?;
                let collates = self.collated_operands(false, true, operands);
                self.syn("between_open", &reference, "((")?;
                for bound in [1, 2] {
                    if bound == 2 {
                        self.syn("between_separator", &reference, ") AND (")?;
                    }
                    let sides = if bound == 1 { [1, 0] } else { [0, 2] };
                    for (side, i) in sides.into_iter().enumerate() {
                        if side == 1 {
                            self.syn("between_operator", &reference, " <= ")?;
                        }
                        if split {
                            if i == 0
                                && rows::realization_of(ast, at(bound)?, self.family).tag == "Float"
                            {
                                self.floated(value, at(0)?, alias)?;
                            } else {
                                self.unfloated(value, i, alias)?;
                            }
                        } else {
                            self.equality_side(casts[i], &reference, |r| {
                                r.compared(value, i, alias, true, collates[i])
                            })?;
                            self.zero(zeroed, &reference)?;
                            self.zero(i == 2 && test == ZeroTest::Zeros, &reference)?;
                        }
                    }
                }
                self.syn("between_close", &reference, "))")?;
                self.span("between", &reference, start);
                return Ok(());
            }
            "between" if splits(ast, self.family, value) => {
                self.syn("between_open", &reference, "(")?;
                for (bound, operator, end, role) in [
                    (1, " >= ", " AND ", "float_comparison_bound"),
                    (2, " <= ", ")", "between_close"),
                ] {
                    if rows::realization_of(ast, at(bound)?, self.family).tag == "Float" {
                        self.floated(value, at(0)?, alias)?;
                    } else {
                        self.unfloated(value, 0, alias)?;
                    }
                    self.syn("between_operator", &reference, operator)?;
                    self.unfloated(value, bound, alias)?;
                    self.syn(role, &reference, end)?;
                }
                self.span("between", &reference, start);
                return Ok(());
            }
            "between" if test == ZeroTest::Bounds => {
                self.syn("between_open", &reference, "(")?;
                self.time_operand(value, 0, alias, true)?;
                self.syn("between_operator", &reference, " >= ")?;
                self.time_operand(value, 1, alias, true)?;
                self.syn("float_comparison_bound", &reference, " AND ")?;
                self.time_operand(value, 0, alias, true)?;
                self.syn("between_operator", &reference, " <= ")?;
                self.time_operand(value, 2, alias, true)?;
                self.syn("between_close", &reference, ")")?;
                self.span("between", &reference, start);
                return Ok(());
            }
            "membership" if test != ZeroTest::Plain => {
                self.pushed.remove(value);
                let negated = value.original.negated(ast);
                let operator = if negated { "!=" } else { "==" };
                self.syn("membership_open", &reference, "(")?;
                let role = "membership_operator";
                self.float_equality(test, operator, role, &reference, |r, side| {
                    r.time_operand(value, side, alias, true)
                })?;
                self.syn("membership_close", &reference, ")")?;
                self.span("membership", &reference, start);
                return Ok(());
            }
            "between" => {
                // A PostgreSQL Text constant or parameter can end in a COLLATE, which a lower
                // bound, a `b_expr`, holds only inside parentheses.
                let collates = self.collated_operands(false, true, operands);
                let ends = !self.takes_collation(value, 1);
                let collated = match at(1)? {
                    RowValue::SQLAnchor(low) => ends && low.physical_type == "pg_text",
                    RowValue::SQLParameterRead(low) => ends && low.physical_type == "pg_text",
                    _ => pg && collates[1],
                };
                let (operator, separator) = if collated {
                    (" BETWEEN (", ") AND ")
                } else {
                    (" BETWEEN ", " AND ")
                };
                let zeroed = self.zeroed_range(value);
                let casts = self.equality_operands(value)?;
                self.syn("between_open", &reference, "(")?;
                self.equality_side(casts[0], &reference, |r| {
                    r.compared(value, 0, alias, true, collates[0])
                })?;
                self.zero(zeroed, &reference)?;
                self.syn("between_operator", &reference, operator)?;
                self.equality_side(casts[1], &reference, |r| {
                    r.compared(value, 1, alias, true, collates[1])
                })?;
                self.zero(zeroed, &reference)?;
                self.syn("between_separator", &reference, separator)?;
                self.equality_side(casts[2], &reference, |r| {
                    r.compared(value, 2, alias, true, collates[2])
                })?;
                self.zero(zeroed, &reference)?;
                self.zero(test == ZeroTest::Zeros, &reference)?;
                self.syn("between_close", &reference, ")")?;
                self.span("between", &reference, start);
                return Ok(());
            }
            "scalar_call" => return self.scalar_call(value, alias, start, test),
            "conditional" => {
                let branches = [at(0)?.clone(), at(2)?.clone()];
                let collates = self.collated_operands(false, false, &branches);
                self.syn("conditional_open", &reference, "(CASE WHEN ")?;
                self.scalar(at(1)?, alias)?;
                self.syn("conditional_then", &reference, " THEN ")?;
                self.scalar(at(0)?, alias)?;
                let alone = [0, 1].map(|branch| self.collated_alone(value, &branches[branch]));
                self.collate(collates[0] || alone[0], &reference)?;
                self.syn("conditional_else", &reference, " ELSE ")?;
                self.scalar(at(2)?, alias)?;
                self.collate(collates[1] || alone[1], &reference)?;
                self.syn("conditional_close", &reference, " END)")?;
                self.span("conditional", &reference, start);
                return Ok(());
            }
            "membership" if self.looked.test(value) == Form::Twice && !self.zeroed(value) => {
                let equal = if value.original.negated(ast) {
                    " <> "
                } else {
                    " = "
                };
                let roles = ["membership_open", "membership_operator", "membership_close"];
                self.equality_twice(value, roles, equal, alias)?;
                self.span("membership", &reference, start);
                return Ok(());
            }
            "membership" => {
                let negated = value.original.negated(ast);
                if operands.len() == 1 {
                    let constant = if negated { "TRUE" } else { "FALSE" };
                    self.syn("membership_constant", &reference, constant)?;
                } else {
                    let collates = self.collated_operands(true, false, operands);
                    let zeroed = self.zeroed(value);
                    // MySQL reads IN of one option as an equality.
                    let casts = if operands.len() == 2 {
                        self.equality_operands(value)?
                    } else {
                        vec![None; operands.len()]
                    };
                    if zeroed || casts.iter().any(Option::is_some) || collates.contains(&true) {
                        self.pushed.remove(value);
                    }
                    // MySQL reads the first column where it does not know the order of the tables.
                    let mut order: Vec<_> = (0..casts.len()).collect();
                    if self.looked.test(value) == Form::Turned {
                        order.reverse();
                    }
                    let first = order[0];
                    self.syn("membership_open", &reference, "(")?;
                    self.equality_side(casts[first], &reference, |r| {
                        r.time_operand(value, first, alias, false)
                    })?;
                    self.collate(collates[first], &reference)?;
                    self.zero(zeroed, &reference)?;
                    let operator = if negated { " NOT IN (" } else { " IN (" };
                    self.syn("membership_operator", &reference, operator)?;
                    for (at, position) in order.into_iter().enumerate().skip(1) {
                        if at > 1 {
                            self.syn("membership_separator", &reference, ", ")?;
                        }
                        self.whole = rows::whole_time(ast, value, position, false);
                        self.equality_side(casts[position], &reference, |r| {
                            r.column_apart(value, position, alias)
                        })?;
                        self.whole = false;
                        self.collate(collates[position], &reference)?;
                        self.zero(zeroed, &reference)?;
                    }
                    self.syn("membership_close", &reference, "))")?;
                }
                self.span("membership", &reference, start);
                return Ok(());
            }
            // Its value, or what `decimals::conversion` puts around it.
            "cast" if tag == "Decimal" => {
                self.scalar(at(0)?, alias)?;
                self.span("cast", &reference, start);
                return Ok(());
            }
            "cast" => {
                let open = if tag == "Text" && pg {
                    "(CAST("
                } else {
                    "CAST("
                };
                self.syn("cast_open", &reference, open)?;
                self.scalar(at(0)?, alias)?;
                let close = match tag {
                    "Float" if pg => " AS pg_catalog.float8)",
                    "Float" => " AS DOUBLE)",
                    _ if pg => " AS pg_catalog.text) COLLATE \"C\")",
                    _ => " AS CHAR(20) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin",
                };
                self.syn("cast_close", &reference, close)?;
                self.span("cast", &reference, start);
                return Ok(());
            }
            _ => {}
        }
        let operator = value
            .original
            .operator(ast)
            .ok_or("AttributeError: operator")?;
        if value.kind == "comparison" && matches!(operator, "like" | "not like") {
            let collates = self.collated_operands(false, true, operands);
            self.syn("comparison_open", &reference, "(")?;
            self.scalar(at(0)?, alias)?;
            self.collate(collates[0], &reference)?;
            self.syn(
                "comparison_operator",
                &reference,
                &operator_token(value, operator).ok_or("KeyError: operator")?,
            )?;
            self.scalar(at(1)?, alias)?;
            self.collate(collates[1], &reference)?;
            self.syn("comparison_escape", &reference, " ESCAPE '!'")?;
            self.syn("comparison_close", &reference, ")")?;
            self.span("comparison", &reference, start);
            return Ok(());
        }
        if value.kind == "arithmetic" && self.duration(value, alias)? {
            self.span("binary", &reference, start);
            return Ok(());
        }
        // S15: a MySQL cell is the plain `(l % r)`.
        if value.kind == "arithmetic" && operator == "%" && tag == "Float" && pg {
            use pietto_observe::_project::project_sql_emission_portable_schema::FLOAT_REMAINDER_TOKENS as T;
            self.syn("float_remainder_open", &reference, T[0])?;
            self.operand(value, 0, alias)?;
            self.syn("float_remainder_between", &reference, T[1])?;
            self.operand(value, 1, alias)?;
            self.syn("float_remainder_close", &reference, T[2])?;
            self.span("binary", &reference, start);
            return Ok(());
        }
        // A guard's second value fails for no operands.
        if self.bare && value.kind == "arithmetic" && ["Int", "Float"].contains(&tag) {
            self.syn("binary_open", &reference, "(")?;
            self.operand(value, 0, alias)?;
            self.syn("arithmetic_operator", &reference, " * 0 + ")?;
            self.operand(value, 1, alias)?;
            self.syn("binary_close", &reference, " * 0)")?;
            self.span("binary", &reference, start);
            return Ok(());
        }
        if rows::mysql_min_product(ast, self.family, value) {
            self.syn("int_product_open", &reference, "(CAST(")?;
            self.operand(value, 0, alias)?;
            self.syn("arithmetic_operator", &reference, " AS DECIMAL(65, 0)) * ")?;
            self.operand(value, 1, alias)?;
            self.syn("int_product_close", &reference, " DIV 1)")?;
            self.span("binary", &reference, start);
            return Ok(());
        }
        let folded = || (operands.iter()).all(|o| _float_literal_value(ast, o).is_some());
        let guard = match operator {
            _ if self.family != "mysql" || self.repeating => None,
            _ if value.kind != "arithmetic" || tag != "Float" => None,
            "*" if folded() => None,
            "*" if self.guards.outer => Some(("product_guard_open", OUTER_PRODUCT_GUARD)),
            "*" => Some(("product_guard_open", PRODUCT_GUARD)),
            "/" if self.guards.outer => Some(("quotient_guard_open", OUTER_QUOTIENT_GUARD)),
            "/" => Some(("quotient_guard_open", QUOTIENT_GUARD)),
            _ => None,
        };
        if let Some((role, rest)) = guard {
            let open = if self.guards.outer {
                "(IF(("
            } else {
                "CASE WHEN ("
            };
            self.syn(role, &reference, open)?;
            for (index, (position, role, text)) in rest.iter().enumerate() {
                // Only the operands that the guard computes first hold guards of their own.
                self.repeating = index > 1;
                self.operand(value, *position, alias)?;
                self.repeating = false;
                self.syn(role, &reference, text)?;
            }
            self.span("binary", &reference, start);
            return Ok(());
        }
        if self.family == "mysql"
            && matches!(operator, "/" | "%")
            && tag == "Int"
            && _divides_guarded(ast, value)
        {
            self.division(value, operator, alias)?;
            self.span("binary", &reference, start);
            return Ok(());
        }
        let roles = OPERATORS
            .iter()
            .find(|(kind, _)| *kind == value.kind)
            .map(|(_, roles)| *roles)
            .ok_or("KeyError: operation kind")?;
        let compares = value.kind == "comparison";
        let orders = compares && !matches!(operator, "==" | "!=");
        let collates = if compares {
            self.collated_operands(!orders, orders, operands)
        } else {
            vec![false; 2]
        };
        let zeroed =
            value.kind == "comparison" && ["==", "!="].contains(&operator) && self.zeroed(value);
        let casts = if matches!((value.kind.as_str(), operator), ("comparison", "==" | "!=")) {
            self.equality_operands(value)?
        } else {
            vec![None; operands.len()]
        };
        // A CAST, a COLLATE or the sum with zero leaves MySQL no equality of two columns.
        let written = collates.contains(&true) || casts.iter().any(Option::is_some);
        if zeroed || test != ZeroTest::Plain || written {
            self.pushed.remove(value);
        } else if self.looked.test(value) == Form::Twice {
            let equal = if operator == "!=" { " <> " } else { " = " };
            self.equality_twice(value, [roles[0], roles[1], roles[2]], equal, alias)?;
            self.span(roles[3], &reference, start);
            return Ok(());
        }
        self.syn(roles[0], &reference, "(")?;
        // No index is to answer an equality that hides its columns.
        let hidden = test == ZeroTest::Twice && self.t.peek() == Some("lookup_key_open");
        let test = if hidden { ZeroTest::Plain } else { test };
        if test != ZeroTest::Plain {
            if test == ZeroTest::Twice {
                let places = rows::operand_places(operands).ok_or("ValueError: two times")?;
                self.twice(places, roles[1], &reference, |r, side| {
                    r.operand(value, side, alias)
                })?;
            } else {
                self.float_equality(test, operator, roles[1], &reference, |r, side| {
                    r.time_operand(value, side, alias, true)
                })?;
            }
            self.syn(roles[2], &reference, ")")?;
            self.span(roles[3], &reference, start);
            return Ok(());
        }
        let order = if self.looked.test(value) == Form::Turned {
            [1, 0]
        } else {
            [0, 1]
        };
        self.equality_side(casts[order[0]], &reference, |r| {
            r.compared(value, order[0], alias, orders, collates[order[0]])
        })?;
        self.zero(zeroed, &reference)?;
        let written = if compares {
            rows::written_operator(self.ast, self.alone, value, operator)
        } else {
            operator
        };
        self.syn(
            roles[1],
            &reference,
            &operator_token(value, written).ok_or("KeyError: operator")?,
        )?;
        self.equality_side(casts[order[1]], &reference, |r| {
            r.compared(value, order[1], alias, orders, collates[order[1]])
        })?;
        self.zero(zeroed, &reference)?;
        self.syn(roles[2], &reference, ")")?;
        self.span(roles[3], &reference, start);
        Ok(())
    }

    /// `a = b` as `COALESCE(a) = b AND a = COALESCE(b)`, and `a <> b` with an OR: no equality of two
    /// columns to MySQL.
    fn equality_twice(
        &mut self,
        value: &Arc<SQLOperation>,
        [open, operator, close]: [&str; 3],
        equal: &str,
        alias: &str,
    ) -> Check<()> {
        let reference = sub(value.original.original_ref());
        for (coalesced, before) in [(0, "("), (1, if equal == " = " { " AND " } else { " OR " })] {
            let role = if coalesced == 0 {
                open
            } else {
                "float_comparison_bound"
            };
            self.syn(role, &reference, before)?;
            self.pushed.insert(value.clone(), coalesced);
            self.whole = rows::whole_time(self.ast, value, 0, false);
            self.column_apart(value, 0, alias)?;
            self.whole = false;
            self.syn(operator, &reference, equal)?;
            self.whole = rows::whole_time(self.ast, value, 1, false);
            self.column_apart(value, 1, alias)?;
            self.whole = false;
        }
        self.syn(close, &reference, ")")
    }

    /// The end of an operation that would fail for the least Int, in a guard's second value.
    pub(super) fn of_zero(&self, is_int: bool) -> &'static str {
        if self.bare && is_int { " * 0)" } else { ")" }
    }

    /// A guarded MySQL Int `/` or `%`: its zero divisor fails unless the dividend is NULL, and a
    /// quotient by 1 is the dividend or a DECIMAL quotient, never `DIV 1`. The test for zero, which
    /// reads the divisor for every dividend, holds the guards of the divisor.
    fn division(&mut self, value: &Arc<SQLOperation>, operator: &str, alias: &str) -> Check<()> {
        const RAISE: &str = "CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)";
        let ast = self.ast;
        let reference = sub(value.original.original_ref());
        let bound = value.operands.iter().any(_reads_slot);
        let mut decimal = operator == "/";
        let outer = self.guards.outer;
        if self.testing {
            self.syn("binary_open", &reference, "(")?;
        } else if bound {
            let open = if outer { "(COALESCE((" } else { "COALESCE((" };
            self.syn("division_guard_coalesce", &reference, open)?;
        } else {
            let open = if outer { "(IF(" } else { "CASE WHEN " };
            self.syn("division_guard_open", &reference, open)?;
            self.operand(value, 1, alias)?;
            self.syn("division_guard_zero", &reference, " = 0 AND ")?;
            self.tested(value, 0, alias)?;
            if outer {
                let text = format!(" IS NOT NULL, {RAISE}, 1) * (");
                self.syn("division_guard_then", &reference, &text)?;
            } else if decimal
                && !value
                    .operands
                    .iter()
                    .any(|operand| _holds_guard(ast, operand))
            {
                decimal = false;
                let text = format!(" IS NOT NULL THEN {RAISE} WHEN ");
                self.syn("division_guard_when", &reference, &text)?;
                self.operand(value, 1, alias)?;
                self.syn("division_guard_one", &reference, " = 1 THEN ")?;
                self.operand(value, 0, alias)?;
                self.syn("division_guard_else", &reference, " ELSE (")?;
            } else {
                let text = format!(" IS NOT NULL THEN {RAISE} ELSE (");
                self.syn("division_guard_then", &reference, &text)?;
            }
        }
        self.operand(value, 0, alias)?;
        let token = if operator == "/" { " DIV " } else { " % " };
        self.syn("arithmetic_operator", &reference, token)?;
        let start = self.t.offset;
        if decimal {
            self.syn("cast_open", &reference, "CAST(")?;
        }
        if bound || self.testing {
            self.operand(value, 1, alias)?;
        } else {
            self.tested(value, 1, alias)?;
        }
        if decimal {
            self.syn("cast_close", &reference, " AS DECIMAL(19, 0))")?;
            self.span("cast", &reference, start);
        }
        if self.testing {
            self.syn("binary_close", &reference, ")")
        } else if !bound {
            let close = if outer { "))" } else { ") END" };
            self.syn("division_guard_close", &reference, close)
        } else {
            let mut parts = Vec::new();
            let mut before = ("division_guard_present", "), CASE WHEN ");
            for operand in &value.operands {
                for test in _null_tests(ast, operand).ok_or("ValueError: division operand")? {
                    self.syn(before.0, &reference, before.1)?;
                    before = ("division_guard_and", " IS NOT NULL AND ");
                    self.tested_part(test, alias)?;
                    parts.push(test);
                }
            }
            if before.0 == "division_guard_present" {
                let text = format!("), {RAISE}){}", if outer { ")" } else { "" });
                return self.syn("division_guard_fail", &reference, &text);
            }
            let text = format!(" IS NOT NULL THEN {RAISE} END)");
            self.syn("division_guard_raise", &reference, &text)?;
            if !outer {
                return Ok(());
            }
            // Each part again, so that MySQL finds the whole NULL where one is.
            for part in parts {
                self.syn("division_guard_minus", &reference, " - (")?;
                self.tested_part(part, alias)?;
                self.syn("division_guard_differs", &reference, " <> ")?;
                self.tested_part(part, alias)?;
                self.syn("division_guard_differs", &reference, ")")?;
            }
            self.syn("division_guard_close", &reference, ")")
        }
    }

    fn tested_part(&mut self, part: &RowValue, alias: &str) -> Check<()> {
        self.testing = true;
        self.scalar(part, alias)?;
        self.testing = false;
        Ok(())
    }

    /// An operand without the guards of its own Int divisions.
    fn tested(&mut self, value: &Arc<SQLOperation>, position: usize, alias: &str) -> Check<()> {
        self.testing = true;
        self.operand(value, position, alias)?;
        self.testing = false;
        Ok(())
    }
}

/// The CASTs of an operation that MySQL may read as an equality. A constant needs none, but an
/// index of integers rounds one that has decimal places and finds its row.
pub(super) fn equality_casts(
    ast: &Ast,
    family: &str,
    value: &SQLOperation,
) -> Check<Vec<Option<decimals::Digits>>> {
    fn fixed(value: &RowValue) -> bool {
        match value {
            RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => true,
            RowValue::SQLOperation(inner) => inner.operands.iter().all(fixed),
            _ => false,
        }
    }
    let tag = |value: &RowValue| rows::realization_of(ast, value, family).tag.clone();
    if value.operands.iter().any(|value| tag(value) == "Float") {
        return Ok(vec![None; value.operands.len()]);
    }
    let int = (value.operands.iter()).any(|value| !fixed(value) && tag(value) == "Int");
    let fraction = |value: &RowValue| {
        tag(value) == "Decimal"
            && decimals::digits_of(ast, family, value).is_some_and(|(_, places)| places > 0)
    };
    let compared = |value: &RowValue| !fixed(value) || int && fraction(value);
    let read: Vec<_> = (value.operands.iter())
        .filter(|value| compared(value))
        .map(|value| rows::realization_of(ast, value, family))
        .collect();
    let read: Vec<_> = read.iter().map(Arc::as_ref).collect();
    let mut casts = decimals::equality(family, &read)?.into_iter();
    Ok((value.operands.iter())
        .map(|value| {
            let cast = compared(value).then(|| casts.next().flatten());
            cast.flatten().filter(|_| !fixed(value))
        })
        .collect())
}
