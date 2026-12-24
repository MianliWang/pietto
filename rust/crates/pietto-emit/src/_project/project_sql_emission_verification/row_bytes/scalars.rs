//! Re-read of scalar values: operators, lists, conditions, constants and parameter reads.

use super::*;
use crate::_project::project_sql_emission_verification::scalars::{
    _divides_guarded, _holds_guard, _null_tests, _reads_slot, _zero_test,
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
        if _null_cast(&whole, position) {
            let reference = sub(value.original.original_ref());
            self.syn("null_cast_open", &reference, "CAST(")?;
            self.scalar(operand, alias)?;
            let physical = parameters::physical(self.family, "Int").ok_or("KeyError")?;
            let close = parameters::anchor_suffix(physical, None).map_err(|_| "ValueError")?;
            self.syn("null_cast_close", &reference, &close)?;
            self.span("null_cast", &reference, start);
            return Ok(());
        }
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

    /// An operand of a test: MySQL compares a `Date` beside a `Timestamp` as a DATETIME(6).
    pub(super) fn civil_operand(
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
        self.float(first)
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
        let ("between", [tested, low, high]) = (value.kind.as_str(), operands.as_slice()) else {
            return false;
        };
        let band = _reads_row(low) || _reads_row(high);
        self.float(tested)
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
        if self.pushed.get(value) != Some(&position) {
            return self.scalar(operand, alias);
        }
        let start = self.t.offset;
        let reference = sub(value.original.original_ref());
        self.syn("equality_coalesce_open", &reference, "COALESCE(")?;
        self.scalar(operand, alias)?;
        self.syn("equality_coalesce_close", &reference, ")")?;
        self.span("equality_coalesce", &reference, start);
        Ok(())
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
        self.answer = match value {
            RowValue::SQLOperation(operation) => match operation.kind.as_str() {
                "logical" => answer,
                "not" => answer.negated(),
                _ => Kept::Any,
            },
            _ => Kept::Any,
        };
        self.tested_scalar(value, alias, test)?;
        self.answer = answer;
        Ok(())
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
        let name = |r: &Self, read: &rows::StageColumn| {
            let bare = r.guards.bare_reads.get(&value_id(value));
            bare.filter(|_| r.bare).unwrap_or(&read.name).clone()
        };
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
                let char = v.column.char_source();
                self.char_open(char, &reference)?;
                self.ident("capture_scope", &sub(&v.capture.r#ref()), &v.scope.name)?;
                self.syn("capture_qualifier", &reference, ".")?;
                let name = name(self, &v.column);
                self.ident("capture_column", &sub(&v.column.terminal), &name)?;
                self.char_close(char, &reference)?;
                self.span("capture", &reference, start);
                Ok(())
            }
            RowValue::SQLStageReference(v) => {
                let reference = sub(v.original.original_ref());
                let scope = v.scope.as_ref().map_or(alias, |s| s.name.as_str());
                let char = v.column.char_source();
                self.char_open(char, &reference)?;
                self.ident("value_scope", &sub(&v.port), scope)?;
                self.syn("value_qualifier", &reference, ".")?;
                let name = name(self, &v.column);
                self.ident("value_column", &sub(&v.column.terminal), &name)?;
                self.char_close(char, &reference)?;
                self.span("reference", &reference, start);
                Ok(())
            }
            RowValue::SQLParameterRead(v) => self.parameter_read(v),
            RowValue::SQLOperation(v) => {
                let tests = self.guards.values.get(v).filter(|_| !self.testing);
                let Some(tests) = tests.cloned() else {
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

    /// One operation, a Decimal one in its own type.
    fn converted(
        &mut self,
        value: &Arc<SQLOperation>,
        alias: &str,
        start: i64,
        test: ZeroTest,
    ) -> Check<()> {
        match decimals::conversion(self.ast, self.family, value) {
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

    /// The CASTs of an operation that MySQL may read as an equality; a constant needs none.
    pub(super) fn equality_operands(
        &self,
        value: &SQLOperation,
    ) -> Check<Vec<Option<decimals::Digits>>> {
        let constant = |value: &&RowValue| {
            matches!(
                value,
                RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_)
            )
        };
        let item = |value| rows::realization_of(self.ast, value, self.family);
        let read: Vec<_> = (value.operands.iter())
            .filter(|value| !constant(value))
            .map(item)
            .collect();
        let read: Vec<_> = read.iter().map(Arc::as_ref).collect();
        let mut casts = decimals::equality(self.family, &read)?.into_iter();
        Ok((value.operands.iter())
            .map(|value| {
                (!constant(&value))
                    .then(|| casts.next().flatten())
                    .flatten()
            })
            .collect())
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
            let close =
                format!(" AS JSON), '$' RETURNING DECIMAL({precision},{scale}) ERROR ON ERROR)");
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
        let suffix =
            parameters::anchor_suffix(&value.physical_type, decimal).map_err(|_| "ValueError")?;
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
                self.syn("anchor_open", &reference, "CAST(")?;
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
                    let suffix = parameters::anchor_suffix(&anchor.physical_type, None)
                        .map_err(|_| "ValueError")?;
                    self.syn("anchor_close", &reference, &suffix)?;
                    self.span("anchor", &reference, start);
                }
                _ => return Err("AttributeError: physical_type"),
            }
        }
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
                self.syn("is_null_open", &reference, "(")?;
                self.scalar(at(0)?, alias)?;
                let test = if value.original.negated(ast) {
                    " IS NOT NULL"
                } else {
                    " IS NULL"
                };
                self.syn("is_null_test", &reference, test)?;
                self.syn("is_null_close", &reference, ")")?;
                self.span("is_null", &reference, start);
                return Ok(());
            }
            "between" if test == ZeroTest::Bounds => {
                self.syn("between_open", &reference, "(")?;
                self.operand(value, 0, alias)?;
                self.syn("between_operator", &reference, " >= ")?;
                self.operand(value, 1, alias)?;
                self.syn("float_comparison_bound", &reference, " AND ")?;
                self.operand(value, 0, alias)?;
                self.syn("between_operator", &reference, " <= ")?;
                self.operand(value, 2, alias)?;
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
                    r.operand(value, side, alias)
                })?;
                self.syn("membership_close", &reference, ")")?;
                self.span("membership", &reference, start);
                return Ok(());
            }
            "between" => {
                // A PostgreSQL Text constant or parameter ends in a COLLATE, which a lower
                // bound, a `b_expr`, holds only inside parentheses.
                let collated = match at(1)? {
                    RowValue::SQLAnchor(low) => low.physical_type == "pg_text",
                    RowValue::SQLParameterRead(low) => low.physical_type == "pg_text",
                    _ => false,
                };
                let (operator, separator) = if collated {
                    (" BETWEEN (", ") AND ")
                } else {
                    (" BETWEEN ", " AND ")
                };
                let zeroed = self.zeroed_range(value);
                let casts = self.equality_operands(value)?;
                self.syn("between_open", &reference, "(")?;
                self.equality_side(casts[0], &reference, |r| r.ordered(value, 0, alias))?;
                self.zero(zeroed, &reference)?;
                self.syn("between_operator", &reference, operator)?;
                self.equality_side(casts[1], &reference, |r| r.ordered(value, 1, alias))?;
                self.zero(zeroed, &reference)?;
                self.syn("between_separator", &reference, separator)?;
                self.equality_side(casts[2], &reference, |r| r.ordered(value, 2, alias))?;
                self.zero(zeroed, &reference)?;
                self.zero(test == ZeroTest::Zeros, &reference)?;
                self.syn("between_close", &reference, ")")?;
                self.span("between", &reference, start);
                return Ok(());
            }
            "scalar_call" => return self.scalar_call(value, alias, start, test),
            "conditional" => {
                self.syn("conditional_open", &reference, "(CASE WHEN ")?;
                self.scalar(at(1)?, alias)?;
                self.syn("conditional_then", &reference, " THEN ")?;
                self.scalar(at(0)?, alias)?;
                self.syn("conditional_else", &reference, " ELSE ")?;
                self.scalar(at(2)?, alias)?;
                self.syn("conditional_close", &reference, " END)")?;
                self.span("conditional", &reference, start);
                return Ok(());
            }
            "membership" => {
                let negated = value.original.negated(ast);
                if operands.len() == 1 {
                    let constant = if negated { "TRUE" } else { "FALSE" };
                    self.syn("membership_constant", &reference, constant)?;
                } else {
                    let zeroed = self.zeroed(value);
                    // MySQL reads IN of one option as an equality.
                    let casts = if operands.len() == 2 {
                        self.equality_operands(value)?
                    } else {
                        vec![None; operands.len()]
                    };
                    if zeroed || casts.iter().any(Option::is_some) {
                        self.pushed.remove(value);
                    }
                    self.syn("membership_open", &reference, "(")?;
                    let side = |r: &mut Self, at| r.column_apart(value, at, alias);
                    self.equality_side(casts[0], &reference, |r| side(r, 0))?;
                    self.zero(zeroed, &reference)?;
                    let operator = if negated { " NOT IN (" } else { " IN (" };
                    self.syn("membership_operator", &reference, operator)?;
                    for (position, cast) in casts.iter().enumerate().skip(1) {
                        if position > 1 {
                            self.syn("membership_separator", &reference, ", ")?;
                        }
                        self.equality_side(*cast, &reference, |r| side(r, position))?;
                        self.zero(zeroed, &reference)?;
                    }
                    self.syn("membership_close", &reference, "))")?;
                }
                self.span("membership", &reference, start);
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
            self.syn("comparison_open", &reference, "(")?;
            self.scalar(at(0)?, alias)?;
            self.syn(
                "comparison_operator",
                &reference,
                &operator_token(value, operator).ok_or("KeyError: operator")?,
            )?;
            self.scalar(at(1)?, alias)?;
            self.syn("comparison_escape", &reference, " ESCAPE '!'")?;
            self.syn("comparison_close", &reference, ")")?;
            self.span("comparison", &reference, start);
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
        let ordered = value.kind == "comparison" && matches!(operator, "<" | "<=" | ">" | ">=");
        let side = if ordered {
            Self::ordered
        } else {
            Self::operand
        };
        let zeroed =
            value.kind == "comparison" && ["==", "!="].contains(&operator) && self.zeroed(value);
        let casts = if matches!((value.kind.as_str(), operator), ("comparison", "==" | "!=")) {
            self.equality_operands(value)?
        } else {
            vec![None; operands.len()]
        };
        // A CAST or the sum with zero leaves MySQL no equality of two columns.
        if zeroed || test != ZeroTest::Plain || casts.iter().any(Option::is_some) {
            self.pushed.remove(value);
        }
        self.syn(roles[0], &reference, "(")?;
        if test != ZeroTest::Plain {
            self.float_equality(test, operator, roles[1], &reference, |r, side| {
                r.operand(value, side, alias)
            })?;
            self.syn(roles[2], &reference, ")")?;
            self.span(roles[3], &reference, start);
            return Ok(());
        }
        self.equality_side(casts[0], &reference, |r| side(r, value, 0, alias))?;
        self.zero(zeroed, &reference)?;
        self.syn(
            roles[1],
            &reference,
            &operator_token(value, operator).ok_or("KeyError: operator")?,
        )?;
        self.equality_side(casts[1], &reference, |r| side(r, value, 1, alias))?;
        self.zero(zeroed, &reference)?;
        self.syn(roles[2], &reference, ")")?;
        self.span(roles[3], &reference, start);
        Ok(())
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
