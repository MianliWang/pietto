//! Scalar values: operators, lists, conditions, constants and parameter reads.

use super::*;
use pietto_semantic::semantic::decimal_types::{Computed, DecimalType};

/// py: `_project/project_sql_emission_rendering.py:227`
pub const OPERATORS: &[(&str, &[&str])] = &[
    (
        "arithmetic",
        &[
            "binary_open",
            "arithmetic_operator",
            "binary_close",
            "binary",
        ],
    ),
    (
        "logical",
        &["binary_open", "logical_operator", "binary_close", "binary"],
    ),
    (
        "comparison",
        &[
            "comparison_open",
            "comparison_operator",
            "comparison_close",
            "comparison",
        ],
    ),
];

// A sum that leaves BIGINT, so that MySQL fails the statement with error 1690. Only a zero Int
// divisor adds 5, by which a route names it.
const ZERO_ELSE: &str =
    " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED) ELSE (";
const ZERO_WHEN: &str =
    " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED) WHEN ";
const ZERO_END: &str =
    " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED) END)";
const ZERO_FAIL: &str = "), CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED))";
// The same in a statement with an outer JOIN, as `rows::MYSQL_OUTER_PRODUCT` is.
const ZERO_FACTOR: &str =
    " IS NOT NULL, CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED), 1) * (";

/// The operator spelling for an already resolved binary expression.
pub(in crate::_project) fn operator_token(node: &SQLOperation, operator: &str) -> Option<String> {
    if node.kind == "comparison" {
        return rows::COMPARISONS
            .iter()
            .find(|(k, _)| *k == operator)
            .map(|(_, v)| (*v).to_owned());
    }
    let storage = &node.realization.storage;
    if operator == "/"
        && storage.len() == 1
        && storage
            .get("kind")
            .is_some_and(|kind| rows::str_is(kind, "my_bigint"))
    {
        // MySQL `/` of integers is DECIMAL; DIV truncates toward zero as PostgreSQL's
        // integer `/` does.
        return Some(" DIV ".to_owned());
    }
    let operator = if node.kind == "logical" {
        operator.to_uppercase()
    } else {
        operator.to_owned()
    };
    Some(format!(" {operator} "))
}

/// What gives both zeros of a Float one value, so that MySQL finds one by the other in a
/// semijoin and in a relation that it stores.
const CANONICAL_ZERO: &str = " + 0e0";
/// The operator of `in` or `not in` of one value.
fn membership(negated: bool) -> &'static str {
    if negated { "!=" } else { "==" }
}

impl<'a> _Writer<'a> {
    /// Whether the operands of an equality take canonical zeros: a MySQL Float one that reads a
    /// row, over the rows of a stored table; one of two row reads in a relation read, or where one
    /// reads another relation; and in a relation read one that reads the row outside. A constant
    /// takes one as well, for it can be `-0.0`.
    pub(super) fn zeroed(&self, value: &SQLOperation) -> bool {
        let operands = value.operands.as_slice();
        let relation = |node: &RowValue| matches!(node, RowValue::SQLBlockRead(_));
        self.float_zeros(operands.first())
            && operands.iter().any(rows::_reads_row)
            && (self.place.over_stored
                || self.reads_outside(operands)
                || rows::compares_rows(operands)
                    && (self.place.read
                        || operands
                            .iter()
                            .flat_map(rows::value_nodes)
                            .any(|n| relation(&n))))
    }

    /// Whether the values of a range take canonical zeros. MySQL finds the rows of a range of one
    /// value by that value, those of a source table only where the bounds are constants. In a stored
    /// one it also finds a row by a value that the range holds between two of its columns.
    fn zeroed_range(&self, value: &SQLOperation) -> bool {
        let operands = value.operands.as_slice();
        let ("between", [operand, low, high]) = (value.kind.as_str(), operands) else {
            return false;
        };
        let bounds = !rows::_reads_row(low) && !rows::_reads_row(high);
        self.float_zeros(Some(operand))
            && operands.iter().any(rows::_reads_row)
            && (self.place.over_stored
                || (bounds || self.place.outside_stored) && self.reads_outside(operands))
    }

    /// Whether these values, in the test of a relation read, read another row than that
    /// relation's: MySQL can look them up beside a constant too.
    fn reads_outside(&self, values: &[RowValue]) -> bool {
        self.place.read
            && (values.iter().flat_map(rows::value_nodes)).any(|node| {
                match (&node, &self.place.own) {
                    (RowValue::SQLCapturedReference(_) | RowValue::SQLBlockRead(_), _) => true,
                    (RowValue::SQLStageReference(field), Some(own)) => {
                        !(field.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, own))
                    }
                    _ => false,
                }
            })
    }

    /// Whether MySQL compares this value as a Float.
    pub(super) fn float_zeros(&self, value: Option<&RowValue>) -> bool {
        self.family() == "mysql"
            && value.is_some_and(|v| rows::realization_of(self.ast, v, "mysql").tag == "Float")
    }

    pub(super) fn canonical_zero(&mut self, zeroed: bool, subject: &Subject) -> Raises<()> {
        if zeroed {
            self.syntax(CANONICAL_ZERO, "float_comparison_zero", subject)?;
        }
        Ok(())
    }

    /// py: line 316
    pub fn constant(&mut self, value: &Constant) -> Raises<()> {
        let ast = self.ast;
        let nodes = parameters::value_nodes(value);
        let (leaf, wrappers) = nodes
            .split_last()
            .ok_or_else(|| unrenderable("empty constant"))?;
        // Python's role is the tag, None ("" here) for an untagged leaf such as a compiled NULL.
        let tag = parameters::tag_of(ast, leaf.original()).unwrap_or_default();
        let mut opened = Vec::new();
        for (index, node) in wrappers.iter().enumerate() {
            opened.push((node, self.offset));
            let reference = Subject::from(node.original().r#ref());
            if let ValueNode::SQLUnary(_) = node {
                let operator = node
                    .original()
                    .operator(ast)
                    .ok_or_else(|| unrenderable("unary operator"))?;
                let literal = !matches!(nodes[index + 1], ValueNode::SQLUnary(_));
                let open = parameters::sign_open(self.family(), tag, operator, literal);
                self.syntax(open, "unary_open", &reference)?;
            } else {
                self.syntax("CAST(", "anchor_open", &reference)?;
            }
        }
        match leaf {
            ValueNode::SQLParameter(parameter) => {
                self.slot(
                    parameter.r#use.server_index,
                    tag,
                    &Subject::from(&parameter.site),
                )?;
            }
            ValueNode::SQLNull(null) => {
                let token = parameters::literal_token(ast, leaf, self.family());
                self.emit(&token, "literal", tag, &Subject::from(&null.site))?;
            }
            ValueNode::SQLLiteral(literal) => {
                let token = parameters::literal_token(ast, leaf, self.family());
                self.emit(&token, "literal", tag, &Subject::from(&literal.site))?;
            }
            _ => return Err(unrenderable("constant leaf")),
        }
        for (node, start) in opened.into_iter().rev() {
            let reference = Subject::from(node.original().r#ref());
            match node {
                ValueNode::SQLUnary(_) => {
                    self.syntax(")", "unary_close", &reference)?;
                    self.enclose("unary", &reference, start);
                }
                ValueNode::SQLAnchor(anchor) => {
                    let suffix = parameters::anchor_suffix(&anchor.physical_type, None)?;
                    self.syntax(&suffix, "anchor_close", &reference)?;
                    self.enclose("anchor", &reference, start);
                }
                _ => return Err(unrenderable("constant wrapper")),
            }
        }
        Ok(())
    }

    /// A placeholder, which stands once: a guard has NULL in its place where it repeats a value.
    fn slot(&mut self, server_index: i64, tag: &str, subject: &Subject) -> Raises<()> {
        if self.bare {
            return self.syntax("NULL", "kept_else", subject);
        }
        let text = self.placeholder(server_index);
        self.emit(&text, "parameter", tag, subject)
    }

    /// py: line 358: CAST(<placeholder> AS <carrier>), the anchor a bound literal uses.
    pub fn parameter_read(&mut self, value: &SQLParameterRead) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(value.original.r#ref());
        let opening = if value.physical_type == "my_uuid_bytes" {
            "UUID_TO_BIN("
        } else {
            "CAST("
        };
        self.syntax(opening, "anchor_open", &reference)?;
        // `value.original.parameter.tag`: a plan parameter read or a window argument.
        let tag = match &value.original {
            Original::Expression(E::ProjectSQLParameterRead(read)) => read.parameter.tag.clone(),
            Original::Compiled(
                pietto_plan::_project::project_sql_plan_expressions::CompiledPlanValue::CompiledParameterRead(read),
            ) => read.parameter.tag.clone(),
            Original::WindowArgument(argument) => argument
                .parameter.as_ref().ok_or_else(|| unrenderable("window parameter"))?.tag.clone(),
            Original::Count(read) => read.parameter.tag.clone(),
            _ => return Err(unrenderable("parameter read")),
        };
        self.slot(value.r#use.server_index, &tag, &reference)?;
        let storage = &value.realization.storage;
        // Python indexes `storage["precision"]`/`["scale"]` only for a Decimal carrier.
        let decimal = storage
            .get("precision")
            .and_then(rows::int_of)
            .zip(storage.get("scale").and_then(rows::int_of));
        let suffix = parameters::anchor_suffix(&value.physical_type, decimal)?;
        self.syntax(&suffix, "anchor_close", &reference)?;
        self.enclose("anchor", &reference, start);
        Ok(())
    }

    /// Cast a typed NULL or the first operand of a widened operation to the
    /// target's signed integer type.
    pub fn operand(&mut self, value: &SQLOperation, position: usize, alias: &str) -> Raises<()> {
        let operand = value
            .operands
            .get(position)
            .ok_or_else(|| unrenderable("operand"))?;
        if rows::null_cast(value, position) {
            let start = self.offset;
            let reference = Subject::from(value.original.original_ref());
            self.syntax("CAST(", "null_cast_open", &reference)?;
            self.scalar(operand, alias)?;
            let close = rows::null_cast_close(self.family());
            self.syntax(&close, "null_cast_close", &reference)?;
            self.enclose("null_cast", &reference, start);
            return Ok(());
        }
        if rows::nested_decimal(value, operand)
            && let RowValue::SQLOperation(nested) = operand
            && rows::decimal_computed(self.ast, self.family(), nested)
                .is_none_or(|computed| !computed.checked)
        {
            return self.operation(nested, alias, self.offset, ZeroTest::Plain);
        }
        let civil = rows::civil_cast(self.ast, self.family(), value, position);
        if !civil && (position != 0 || !rows::int8_widened(self.ast, self.family(), value)) {
            return self.column_apart(value, position, alias);
        }
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let (open, close, role, suffix) = if civil {
            ("cast_open", "cast_close", "cast", " AS DATETIME(6))")
        } else if self.family() == "mysql" {
            ("cast_open", "cast_close", "cast", " AS SIGNED)")
        } else {
            (
                "int8_widen_open",
                "int8_widen_close",
                "int8_widen",
                rows::INT8_WIDEN[1],
            )
        };
        self.syntax(rows::INT8_WIDEN[0], open, &reference)?;
        self.scalar(operand, alias)?;
        self.syntax(suffix, close, &reference)?;
        self.enclose(role, &reference, start);
        Ok(())
    }

    /// An operand of a comparison without a cast, coalesced where MySQL would misread the
    /// equality of two columns (`pushed_equalities`).
    fn column_apart(&mut self, value: &SQLOperation, position: usize, alias: &str) -> Raises<()> {
        let operand = (value.operands.get(position)).ok_or_else(|| unrenderable("operand"))?;
        if self.pushed.get(value) != Some(&position) {
            return self.scalar(operand, alias);
        }
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        self.syntax("COALESCE(", "equality_coalesce_open", &reference)?;
        self.scalar(operand, alias)?;
        self.syntax(")", "equality_coalesce_close", &reference)?;
        self.enclose("equality_coalesce", &reference, start);
        Ok(())
    }

    /// py: line 498: one list operation of its row (S06).
    pub fn list_operation(&mut self, value: &Arc<SQLListOperation>, alias: &str) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let read = &value.read;
        let port = Subject::from(&value.port);
        let scope = read
            .scope
            .as_ref()
            .map_or(alias, |symbol| symbol.name.as_str());
        let count = |w: &mut Self| -> Raises<()> {
            w.identifier(scope, "list_scope", &port)?;
            w.syntax(".", "qualifier", &reference)?;
            w.identifier(&read.count, "list_count", &port)
        };
        if value.operation == "len" && value.operands.is_empty() {
            count(self)?;
            self.enclose("list_operation", &reference, start);
            return Ok(());
        }
        self.syntax("CASE WHEN ", "list_open", &reference)?;
        count(self)?;
        self.syntax(" IS NULL THEN NULL ELSE ", "list_present", &reference)?;
        let (summed, test) = match (value.operation.as_str(), value.operands.as_slice()) {
            ("sum", [term]) => (Some(term), None),
            ("sum", [term, test]) => (Some(term), Some(test)),
            ("any", [test]) => (None, Some(test)),
            _ => return Err(unrenderable("list operation")),
        };
        if let Some(summed) = summed {
            self.syntax(
                "COALESCE((SELECT CAST(SUM(CAST(",
                "list_sum_open",
                &reference,
            )?;
            self.scalar(summed, alias)?;
            self.syntax(
                " AS pg_catalog.int8)) AS pg_catalog.int8)",
                "list_sum_cast",
                &reference,
            )?;
        } else {
            self.syntax("EXISTS (SELECT 1", "list_any_open", &reference)?;
        }
        self.syntax(" FROM ROWS FROM (", "list_rows_open", &reference)?;
        for (index, array) in read.arrays.iter().enumerate() {
            if index > 0 {
                self.syntax(", ", "separator", &reference)?;
            }
            self.syntax(
                &format!("{}(", rows::LIST_FUNCTION),
                "list_function",
                &reference,
            )?;
            self.identifier(scope, "list_scope", &port)?;
            self.syntax(".", "qualifier", &reference)?;
            self.identifier(array, "list_array", &port)?;
            self.syntax(")", "list_function_close", &reference)?;
        }
        self.syntax(") AS ", "list_alias", &reference)?;
        let symbol = value
            .symbol
            .as_ref()
            .ok_or_else(|| unrenderable("list row alias"))?;
        self.identifier(&symbol.name, "list_rows_scope", &reference)?;
        self.syntax(" (", "list_columns_open", &reference)?;
        // The column names are ordinal. Resolve the collected terminals once,
        // in order, rather than cloning the entire list for each column.
        let group =
            collecting::original_group(&read.group).ok_or_else(|| unrenderable("list group"))?;
        let children = group.collect.child_refs();
        if children.len() != read.arrays.len()
            || group.lateral.target.named_width() != Some(children.len())
        {
            return Err(unrenderable("list column count"));
        }
        for (index, child) in children.iter().enumerate() {
            if index > 0 {
                self.syntax(", ", "separator", &reference)?;
            }
            self.identifier(&format!("c{index}"), "list_column", &Subject::from(child))?;
        }
        self.syntax(")", "list_columns_close", &reference)?;
        if let Some(test) = test {
            self.syntax(" WHERE ", "list_where", &reference)?;
            self.scalar(test, alias)?;
        }
        let close = if value.operation == "sum" {
            "), 0) END"
        } else {
            ") END"
        };
        self.syntax(close, "list_close", &reference)?;
        self.enclose("list_operation", &reference, start);
        Ok(())
    }

    /// The condition of an ON, a WHERE or a test.
    pub(super) fn condition(&mut self, value: &RowValue, alias: &str, place: Place) -> Raises<()> {
        if self.family() == "mysql" {
            let (compared, joined) = split_tests(self.ast, Some(value), place);
            self.compared.extend(compared);
            if self.outer && place != Place::Test {
                (self.compared).extend(joined.into_iter().map(|(read, _)| read));
            }
        }
        let kept = std::mem::replace(&mut self.kept, Kept::True);
        self.scalar(value, alias)?;
        self.kept = kept;
        Ok(())
    }

    /// py: line 563: one admitted tree; a reference with its own scope reads that relation.
    pub fn scalar(&mut self, value: &RowValue, alias: &str) -> Raises<()> {
        let kept = self.kept;
        self.kept = match value {
            RowValue::SQLOperation(operation) if operation.kind == "logical" => kept,
            RowValue::SQLOperation(operation) if operation.kind == "not" => kept.negated(),
            _ => Kept::Any,
        };
        self.kept_value(value, alias, kept)?;
        self.kept = kept;
        Ok(())
    }

    fn kept_value(&mut self, value: &RowValue, alias: &str, kept: Kept) -> Raises<()> {
        if let Some(index) = self.clock_index
            && let RowValue::SQLOperation(operation) = value
            && now(value)
        {
            return self.clock_read(operation, index);
        }
        let start = self.offset;
        let name = |w: &Self, read: &StageColumn| {
            let bare = w.guards.bare_reads.get(&value_id(value));
            bare.filter(|_| w.bare).unwrap_or(&read.name).clone()
        };
        let value = match value {
            // Neither is NULL for a missing row, and MySQL may refuse a second read of a relation.
            RowValue::SQLBlockRead(read) if self.bare => {
                let reference = Subject::from(read.original.original_ref());
                return self.syntax("NULL", "kept_else", &reference);
            }
            RowValue::SQLListOperation(read) if self.bare => {
                let reference = Subject::from(read.original.original_ref());
                return self.syntax("NULL", "kept_else", &reference);
            }
            RowValue::SQLBlockRead(read) if matches!(read.kind.as_str(), "in" | "not_in") => {
                return self.block_membership(read, alias);
            }
            RowValue::SQLBlockRead(read) => return self.block_read(read, alias),
            RowValue::SQLListOperation(operation) => return self.list_operation(operation, alias),
            RowValue::SQLCapturedReference(captured) => {
                let reference = Subject::from(captured.original.original_ref());
                let char = captured.column.char_source();
                self.char_open(char, &reference)?;
                self.identifier(
                    &captured.scope.name,
                    "capture_scope",
                    &Subject::from(&captured.capture.r#ref()),
                )?;
                self.syntax(".", "capture_qualifier", &reference)?;
                self.identifier(
                    &name(self, &captured.column),
                    "capture_column",
                    &Subject::from(&captured.column.terminal),
                )?;
                self.char_close(char, &reference)?;
                self.enclose("capture", &reference, start);
                return Ok(());
            }
            RowValue::SQLStageReference(stage) => {
                let reference = Subject::from(stage.original.original_ref());
                let scope = stage
                    .scope
                    .as_ref()
                    .map_or(alias, |symbol| symbol.name.as_str());
                let char = stage.column.char_source();
                self.char_open(char, &reference)?;
                self.identifier(scope, "value_scope", &Subject::from(&stage.port))?;
                self.syntax(".", "value_qualifier", &reference)?;
                self.identifier(
                    &name(self, &stage.column),
                    "value_column",
                    &Subject::from(&stage.column.terminal),
                )?;
                self.char_close(char, &reference)?;
                self.enclose("reference", &reference, start);
                return Ok(());
            }
            RowValue::SQLParameterRead(read) => return self.parameter_read(read),
            RowValue::SQLNull(null) => return self.constant(&Constant::SQLNull(null.clone())),
            RowValue::SQLAnchor(anchor) => {
                return self.constant(&Constant::SQLAnchor(anchor.clone()));
            }
            RowValue::SQLUnary(unary) => return self.constant(&Constant::SQLUnary(unary.clone())),
            RowValue::SQLOperation(operation) => operation,
        };
        // What a guard tests again follows the conditions that a CASE in it would test.
        let tests = self.guards.values.get(value).filter(|_| !self.testing);
        let Some(tests) = tests.cloned() else {
            return self.converted(value, kept, alias, start);
        };
        let reference = Subject::from(value.original.original_ref());
        guarded(self, Some(&tests), alias, &reference, |w| {
            let start = w.offset;
            w.converted(value, kept, alias, start)
        })
    }

    /// One operation, a Decimal one in its own type.
    fn converted(
        &mut self,
        value: &Arc<SQLOperation>,
        kept: Kept,
        alias: &str,
        start: i64,
    ) -> Raises<()> {
        match rows::decimal_conversion(self.ast, self.family(), value) {
            Some(computed) => self.decimal(value, computed, alias, start),
            None => {
                let test = if self.zeroed(value) || self.zeroed_range(value) {
                    ZeroTest::Plain
                } else {
                    self.operation_zeros(value, kept)
                };
                self.operation(value, alias, start, test)
            }
        }
    }

    /// One side of a MySQL equality of two exact numbers, in the type in which MySQL compares them.
    pub fn equality_side(
        &mut self,
        digits: Option<DecimalType>,
        reference: &Subject,
        side: impl FnOnce(&mut Self) -> Raises<()>,
    ) -> Raises<()> {
        let Some(digits) = digits else {
            return side(self);
        };
        let start = self.offset;
        self.syntax("CAST(", "cast_open", reference)?;
        side(self)?;
        self.syntax(
            &rows::decimal_cast("mysql", digits),
            "cast_close",
            reference,
        )?;
        self.enclose("cast", reference, start);
        Ok(())
    }

    /// One Decimal operation in its own type, which fails where its value does not fit it.
    fn decimal(
        &mut self,
        value: &Arc<SQLOperation>,
        computed: Computed,
        alias: &str,
        start: i64,
    ) -> Raises<()> {
        let family = self.family();
        let reference = Subject::from(value.original.original_ref());
        let ([open, close], roles) = if family == "mysql" && computed.checked && !self.bare {
            let roles = ["decimal_guard_open", "decimal_guard_close"];
            (rows::decimal_guard(computed.digits), roles)
        } else {
            let roles = ["decimal_cast_open", "decimal_cast_close"];
            // CAST warns of a value outside the type.
            let zero = if self.bare { " * 0" } else { "" };
            let close = zero.to_owned() + &rows::decimal_cast(family, computed.digits);
            (["CAST(".to_owned(), close], roles)
        };
        self.syntax(&open, roles[0], &reference)?;
        self.operation(value, alias, self.offset, ZeroTest::Plain)?;
        self.syntax(&close, roles[1], &reference)?;
        self.enclose("decimal", &reference, start);
        Ok(())
    }

    /// The `zero_test` of an equality of two Floats, `Plain` for anything else.
    fn operation_zeros(&mut self, value: &SQLOperation, kept: Kept) -> ZeroTest {
        let (operator, left, right) = match (value.kind.as_str(), value.operands.as_slice()) {
            ("comparison", [left, right]) => match value.original.operator(self.ast) {
                Some(operator @ ("==" | "!=")) => (operator, left, right),
                _ => return ZeroTest::Plain,
            },
            ("membership", [left, right]) => {
                (membership(value.original.negated(self.ast)), left, right)
            }
            ("scalar_call", [left, right])
                if value.original.callee_name() == Some("same_value") =>
            {
                ("same_value", left, right)
            }
            ("between", [tested, low, high]) => {
                let [value, low, high] = [tested, low, high].map(|part| self.zero_operand(part));
                let float = self.float_zeros(Some(tested));
                return self.ordered_test(float, range_test(kept, value, low, high));
            }
            _ => return ZeroTest::Plain,
        };
        let float = self.float_zeros(Some(left));
        let operands = [self.zero_operand(left), self.zero_operand(right)];
        self.zeros(float, operator, kept, operands)
    }

    /// The `zero_test` of an equality, when the statement reads an index in order.
    pub(super) fn zeros(
        &mut self,
        float: bool,
        operator: &str,
        kept: Kept,
        [left, right]: [Operand; 2],
    ) -> ZeroTest {
        let float = float && self.family() == "mysql";
        self.ordered_test(float, zero_test(operator, kept, left, right))
    }

    fn ordered_test(&mut self, float: bool, test: ZeroTest) -> ZeroTest {
        self.zero_tests |= float && test != ZeroTest::Plain;
        if float && self.in_order {
            test
        } else {
            ZeroTest::Plain
        }
    }

    fn zero_operand(&self, value: &RowValue) -> Operand {
        match value {
            RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_) => Operand::Field,
            RowValue::SQLNull(_) => Operand::Nonzero,
            _ if rows::_reads_row(value) => Operand::Row,
            // The literal of a `?` is only its default.
            _ if rows::mysql_reads_slot(value) => Operand::Slot,
            _ => match rows::_float_literal_value(self.ast, value) {
                Some(0.0) => Operand::Zero,
                Some(_) => Operand::Nonzero,
                None => Operand::Constant,
            },
        }
    }

    /// An equality of two sides, each written by `write`, as `test` says; `role` is that of its
    /// operators.
    pub(super) fn float_equality<S: Copy>(
        &mut self,
        test: ZeroTest,
        operator: &str,
        [left, right]: [S; 2],
        role: &str,
        subject: &Subject,
        mut write: impl FnMut(&mut Self, S) -> Raises<()>,
    ) -> Raises<()> {
        let (equal, low, joined, high, listed) = match operator {
            "!=" => (" <> ", " < ", " OR ", " > ", " NOT IN ("),
            "same_value" => (" <=> ", " >= ", " AND ", " <= ", " IN ("),
            _ => (" = ", " >= ", " AND ", " <= ", " IN ("),
        };
        if let ZeroTest::Listed { reversed } = test {
            write(self, if reversed { right } else { left })?;
            self.syntax(listed, role, subject)?;
            write(self, if reversed { left } else { right })?;
            return self.syntax(", NULL)", "float_comparison_null", subject);
        }
        if matches!(test, ZeroTest::Bounds | ZeroTest::Join) {
            write(self, left)?;
            self.syntax(low, role, subject)?;
            write(self, right)?;
            self.syntax(joined, "float_comparison_bound", subject)?;
            write(self, left)?;
            self.syntax(high, role, subject)?;
            write(self, right)?;
            if test == ZeroTest::Bounds {
                return Ok(());
            }
            self.syntax(joined, "float_comparison_bound", subject)?;
        }
        let zeroed = test != ZeroTest::Plain;
        write(self, left)?;
        self.canonical_zero(zeroed, subject)?;
        self.syntax(equal, role, subject)?;
        write(self, right)?;
        self.canonical_zero(zeroed, subject)
    }

    /// `scalar` of one `SQLOperation`.
    fn operation(
        &mut self,
        value: &SQLOperation,
        alias: &str,
        start: i64,
        test: ZeroTest,
    ) -> Raises<()> {
        let ast = self.ast;
        let family = self.family();
        let reference = Subject::from(value.original.original_ref());
        let operands = value.operands.as_slice();
        let tag = value.realization.tag.as_str();
        let (left, right) = match (value.kind.as_str(), operands) {
            ("sign", [_]) => {
                let operator = value
                    .original
                    .operator(ast)
                    .ok_or_else(|| unrenderable("operator"))?;
                let open = parameters::sign_open(family, tag, operator, false);
                self.syntax(open, "unary_open", &reference)?;
                self.operand(value, 0, alias)?;
                // The least Int has no opposite.
                let zero = self.bare && tag == "Int";
                let close = if zero { " * 0)" } else { ")" };
                self.syntax(close, "unary_close", &reference)?;
                self.enclose("unary", &reference, start);
                return Ok(());
            }
            ("not", [operand]) => {
                self.syntax("(NOT ", "not_open", &reference)?;
                self.scalar(operand, alias)?;
                self.syntax(")", "not_close", &reference)?;
                self.enclose("not", &reference, start);
                return Ok(());
            }
            ("null_test", [operand]) => {
                self.syntax("(", "is_null_open", &reference)?;
                self.scalar(operand, alias)?;
                let test = if value.original.negated(ast) {
                    " IS NOT NULL"
                } else {
                    " IS NULL"
                };
                self.syntax(test, "is_null_test", &reference)?;
                self.syntax(")", "is_null_close", &reference)?;
                self.enclose("is_null", &reference, start);
                return Ok(());
            }
            ("between", [_, low, _]) => {
                // PostgreSQL takes a COLLATE in the lower bound only inside parentheses.
                let collated = match low {
                    RowValue::SQLAnchor(anchor) => anchor.physical_type == "pg_text",
                    RowValue::SQLParameterRead(read) => read.physical_type == "pg_text",
                    _ => false,
                };
                let (open, close) = if collated {
                    (" BETWEEN (", ") AND ")
                } else {
                    (" BETWEEN ", " AND ")
                };
                let zeroed = self.zeroed_range(value);
                let casts = rows::equality_operands(ast, family, value);
                self.syntax("(", "between_open", &reference)?;
                if test == ZeroTest::Bounds {
                    self.operand(value, 0, alias)?;
                    self.syntax(" >= ", "between_operator", &reference)?;
                    self.operand(value, 1, alias)?;
                    self.syntax(" AND ", "float_comparison_bound", &reference)?;
                    self.operand(value, 0, alias)?;
                    self.syntax(" <= ", "between_operator", &reference)?;
                    self.operand(value, 2, alias)?;
                    self.syntax(")", "between_close", &reference)?;
                    self.enclose("between", &reference, start);
                    return Ok(());
                }
                self.equality_side(casts[0], &reference, |w| w.ordered(value, 0, alias))?;
                self.canonical_zero(zeroed, &reference)?;
                self.syntax(open, "between_operator", &reference)?;
                self.equality_side(casts[1], &reference, |w| w.ordered(value, 1, alias))?;
                self.canonical_zero(zeroed, &reference)?;
                self.syntax(close, "between_separator", &reference)?;
                self.equality_side(casts[2], &reference, |w| w.ordered(value, 2, alias))?;
                self.canonical_zero(zeroed, &reference)?;
                self.canonical_zero(test == ZeroTest::Zeros, &reference)?;
                self.syntax(")", "between_close", &reference)?;
                self.enclose("between", &reference, start);
                return Ok(());
            }
            ("scalar_call", _) => return self.scalar_call(value, alias, start, test),
            ("conditional", [yes, test, no]) => {
                self.syntax("(CASE WHEN ", "conditional_open", &reference)?;
                self.scalar(test, alias)?;
                self.syntax(" THEN ", "conditional_then", &reference)?;
                self.scalar(yes, alias)?;
                self.syntax(" ELSE ", "conditional_else", &reference)?;
                self.scalar(no, alias)?;
                self.syntax(" END)", "conditional_close", &reference)?;
                self.enclose("conditional", &reference, start);
                return Ok(());
            }
            ("membership", [_, rest @ ..]) => {
                let negated = value.original.negated(ast);
                if rest.is_empty() {
                    let constant = if negated { "TRUE" } else { "FALSE" };
                    self.syntax(constant, "membership_constant", &reference)?;
                } else if test != ZeroTest::Plain {
                    self.pushed.remove(value);
                    let operator = membership(negated);
                    self.syntax("(", "membership_open", &reference)?;
                    let role = "membership_operator";
                    self.float_equality(test, operator, [0, 1], role, &reference, |w, side| {
                        w.operand(value, side, alias)
                    })?;
                    self.syntax(")", "membership_close", &reference)?;
                } else {
                    let zeroed = self.zeroed(value);
                    let casts = rows::equality_operands(ast, family, value);
                    if zeroed || casts.iter().any(Option::is_some) {
                        self.pushed.remove(value);
                    }
                    self.syntax("(", "membership_open", &reference)?;
                    let side = |w: &mut Self, at| w.column_apart(value, at, alias);
                    self.equality_side(casts[0], &reference, |w| side(w, 0))?;
                    self.canonical_zero(zeroed, &reference)?;
                    let operator = if negated { " NOT IN (" } else { " IN (" };
                    self.syntax(operator, "membership_operator", &reference)?;
                    for (position, cast) in casts.iter().enumerate().skip(1) {
                        if position > 1 {
                            self.syntax(", ", "membership_separator", &reference)?;
                        }
                        self.equality_side(*cast, &reference, |w| side(w, position))?;
                        self.canonical_zero(zeroed, &reference)?;
                    }
                    self.syntax("))", "membership_close", &reference)?;
                }
                self.enclose("membership", &reference, start);
                return Ok(());
            }
            ("cast", [operand]) => {
                let (open, close) = match (tag, family) {
                    ("Float", "postgres") => ("CAST(", " AS pg_catalog.float8)"),
                    ("Float", _) => ("CAST(", " AS DOUBLE)"),
                    (_, "postgres") => ("(CAST(", " AS pg_catalog.text) COLLATE \"C\")"),
                    _ => (
                        "CAST(",
                        " AS CHAR(20) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin",
                    ),
                };
                self.syntax(open, "cast_open", &reference)?;
                self.scalar(operand, alias)?;
                self.syntax(close, "cast_close", &reference)?;
                self.enclose("cast", &reference, start);
                return Ok(());
            }
            ("logical" | "arithmetic" | "comparison", [left, right]) => (left, right),
            _ => return Err(unrenderable("operation")),
        };
        let operator = value
            .original
            .operator(ast)
            .ok_or_else(|| unrenderable("operator"))?;
        if value.kind == "comparison" && matches!(operator, "like" | "not like") {
            self.syntax("(", "comparison_open", &reference)?;
            self.scalar(left, alias)?;
            let token = operator_token(value, operator).ok_or_else(|| unrenderable("operator"))?;
            self.syntax(&token, "comparison_operator", &reference)?;
            self.scalar(right, alias)?;
            self.syntax(" ESCAPE '!'", "comparison_escape", &reference)?;
            self.syntax(")", "comparison_close", &reference)?;
            self.enclose("comparison", &reference, start);
            return Ok(());
        }
        // S15: a MySQL cell is the plain `(l % r)`.
        if value.kind == "arithmetic" && operator == "%" && tag == "Float" && family == "postgres" {
            use pietto_observe::_project::project_sql_emission_portable_schema::FLOAT_REMAINDER_TOKENS as T;
            self.syntax(T[0], "float_remainder_open", &reference)?;
            self.scalar(left, alias)?;
            self.syntax(T[1], "float_remainder_between", &reference)?;
            self.scalar(right, alias)?;
            self.syntax(T[2], "float_remainder_close", &reference)?;
            self.enclose("binary", &reference, start);
            return Ok(());
        }
        if self.bare && value.kind == "arithmetic" && matches!(tag, "Int" | "Float") {
            self.syntax("(", "binary_open", &reference)?;
            self.operand(value, 0, alias)?;
            self.syntax(" * 0 + ", "arithmetic_operator", &reference)?;
            self.operand(value, 1, alias)?;
            self.syntax(" * 0)", "binary_close", &reference)?;
            self.enclose("binary", &reference, start);
            return Ok(());
        }
        if !self.repeating && rows::mysql_guarded_product(ast, family, value) {
            let tokens = match self.guards.outer {
                true => &rows::MYSQL_OUTER_PRODUCT,
                false => &rows::MYSQL_PRODUCT_GUARD,
            };
            return self.guard(value, alias, start, tokens);
        }
        if !self.repeating && rows::mysql_guarded_quotient(ast, family, value) {
            let tokens = match self.guards.outer {
                true => &rows::MYSQL_OUTER_QUOTIENT,
                false => &rows::MYSQL_QUOTIENT_GUARD,
            };
            return self.guard(value, alias, start, tokens);
        }
        if rows::mysql_guarded_division(ast, family, value) {
            return self.division(value, alias, start);
        }
        let roles = OPERATORS
            .iter()
            .find(|(kind, _)| *kind == value.kind)
            .map(|(_, roles)| *roles)
            .ok_or_else(|| unrenderable("operation"))?;
        let zeroed = matches!(operator, "==" | "!=") && self.zeroed(value);
        let casts = rows::equality_operands(ast, family, value);
        // A CAST or the sum with zero leaves MySQL no equality of two columns.
        if zeroed || test != ZeroTest::Plain || casts.iter().any(Option::is_some) {
            self.pushed.remove(value);
        }
        self.syntax("(", roles[0], &reference)?;
        if test != ZeroTest::Plain {
            self.float_equality(test, operator, [0, 1], roles[1], &reference, |w, side| {
                w.operand(value, side, alias)
            })?;
            self.syntax(")", roles[2], &reference)?;
            self.enclose(roles[3], &reference, start);
            return Ok(());
        }
        let ordered = value.kind == "comparison" && matches!(operator, "<" | "<=" | ">" | ">=");
        let side = if ordered {
            Self::ordered
        } else {
            Self::operand
        };
        self.equality_side(casts[0], &reference, |w| side(w, value, 0, alias))?;
        self.canonical_zero(zeroed, &reference)?;
        let token = operator_token(value, operator).ok_or_else(|| unrenderable("operator"))?;
        self.syntax(&token, roles[1], &reference)?;
        self.equality_side(casts[1], &reference, |w| side(w, value, 1, alias))?;
        self.canonical_zero(zeroed, &reference)?;
        self.syntax(")", roles[2], &reference)?;
        self.enclose(roles[3], &reference, start);
        Ok(())
    }

    /// A MySQL Int `/` or `%` whose divisor can be zero (rows::mysql_guarded_division). With a
    /// `?`, which stands once, a NULL result of operands that are not NULL is a zero divisor. A
    /// quotient that does not test its divisor for 1 divides as DECIMAL, as `DIV` fails MIN / 1;
    /// such a `DIV` does not read the divisor of a NULL, so the test for zero holds its guards. In a
    /// statement with an outer JOIN it is NULL outside every CASE where an operand is.
    fn division(&mut self, value: &SQLOperation, alias: &str, start: i64) -> Raises<()> {
        let ast = self.ast;
        let reference = Subject::from(value.original.original_ref());
        let operator = value.original.operator(ast).unwrap_or_default();
        let slots = value.operands.iter().any(rows::mysql_reads_slot);
        let outer = self.guards.outer && !self.testing;
        let one = operator == "/"
            && !(self.testing || slots || outer)
            && !(value.operands.iter()).any(|operand| rows::mysql_holds_guard(ast, operand));
        if self.testing {
            self.syntax("(", "binary_open", &reference)?;
        } else if slots {
            let open = if outer { "(COALESCE((" } else { "COALESCE((" };
            self.syntax(open, "division_guard_coalesce", &reference)?;
        } else {
            let open = if outer { "(IF(" } else { "CASE WHEN " };
            self.syntax(open, "division_guard_open", &reference)?;
            self.operand(value, 1, alias)?;
            self.syntax(" = 0 AND ", "division_guard_zero", &reference)?;
            self.test(value, 0, alias)?;
            if one {
                self.syntax(ZERO_WHEN, "division_guard_when", &reference)?;
                self.operand(value, 1, alias)?;
                self.syntax(" = 1 THEN ", "division_guard_one", &reference)?;
                self.operand(value, 0, alias)?;
                self.syntax(" ELSE (", "division_guard_else", &reference)?;
            } else {
                let then = if outer { ZERO_FACTOR } else { ZERO_ELSE };
                self.syntax(then, "division_guard_then", &reference)?;
            }
        }
        self.operand(value, 0, alias)?;
        let token = operator_token(value, operator).ok_or_else(|| unrenderable("operator"))?;
        self.syntax(&token, "arithmetic_operator", &reference)?;
        let decimal = (operator == "/" && !one).then_some(self.offset);
        if decimal.is_some() {
            self.syntax("CAST(", "cast_open", &reference)?;
        }
        if self.testing || slots {
            self.operand(value, 1, alias)?;
        } else {
            self.test(value, 1, alias)?;
        }
        if let Some(start) = decimal {
            self.syntax(" AS DECIMAL(19, 0))", "cast_close", &reference)?;
            self.enclose("cast", &reference, start);
        }
        if self.testing {
            self.syntax(")", "binary_close", &reference)?;
        } else if !slots {
            let close = if outer { "))" } else { ") END" };
            self.syntax(close, "division_guard_close", &reference)?;
        } else {
            let mut parts = Vec::new();
            for operand in &value.operands {
                parts.extend(
                    rows::mysql_present_operands(ast, operand)
                        .ok_or_else(|| unrenderable("division operand"))?,
                );
            }
            for (index, part) in parts.iter().enumerate() {
                if index == 0 {
                    self.syntax("), CASE WHEN ", "division_guard_present", &reference)?;
                } else {
                    self.syntax(" IS NOT NULL AND ", "division_guard_and", &reference)?;
                }
                self.tested(part, alias)?;
            }
            if parts.is_empty() {
                let close = if outer { ")" } else { "" };
                let text = format!("{ZERO_FAIL}{close}");
                self.syntax(&text, "division_guard_fail", &reference)?;
            } else {
                self.syntax(ZERO_END, "division_guard_raise", &reference)?;
            }
            if outer && !parts.is_empty() {
                for part in &parts {
                    self.syntax(" - (", "division_guard_minus", &reference)?;
                    self.tested(part, alias)?;
                    self.syntax(" <> ", "division_guard_differs", &reference)?;
                    self.tested(part, alias)?;
                    self.syntax(")", "division_guard_differs", &reference)?;
                }
                self.syntax(")", "division_guard_close", &reference)?;
            }
        }
        self.enclose("binary", &reference, start);
        Ok(())
    }

    fn tested(&mut self, part: &RowValue, alias: &str) -> Raises<()> {
        self.testing = true;
        self.scalar(part, alias)?;
        self.testing = false;
        Ok(())
    }

    /// One operand without the guards of its own Int divisions.
    fn test(&mut self, value: &SQLOperation, position: usize, alias: &str) -> Raises<()> {
        self.testing = true;
        self.operand(value, position, alias)?;
        self.testing = false;
        Ok(())
    }

    /// A MySQL Float operation under its guard, whose first two operands hold their own guards.
    fn guard(
        &mut self,
        value: &SQLOperation,
        alias: &str,
        start: i64,
        tokens: &[rows::GuardToken],
    ) -> Raises<()> {
        let reference = Subject::from(value.original.original_ref());
        for (index, (operand, role, text)) in tokens.iter().enumerate() {
            if let Some(position) = operand {
                self.repeating = index > 2;
                self.operand(value, *position, alias)?;
                self.repeating = false;
            }
            self.syntax(text, role, &reference)?;
        }
        self.enclose("binary", &reference, start);
        Ok(())
    }
}
