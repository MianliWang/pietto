//! Scalar values: operators, lists, conditions, constants and parameter reads.

use super::*;
use pietto_semantic::semantic::decimal_types::{Computed, DecimalType};
use pietto_sql::sql::postgres_durations::Form as TimeForm;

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
// server fault: two-zeros-in-a-lookup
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
        self.any_float(operands)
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
        let ("between", [_, low, high]) = (value.kind.as_str(), operands) else {
            return false;
        };
        let bounds = !rows::_reads_row(low) && !rows::_reads_row(high);
        self.any_float(operands)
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

    /// Whether MySQL compares these values as Floats, as it does a Decimal beside one.
    pub(super) fn any_float(&self, values: &[RowValue]) -> bool {
        self.family() == "mysql"
            && (values.iter()).any(|v| rows::realization_of(self.ast, v, "mysql").tag == "Float")
    }

    /// The canonical zero of the operand before it of the equality `subject`, when `zeroed`.
    pub(super) fn canonical_zero(&mut self, zeroed: bool, subject: &Subject) -> Raises<()> {
        if zeroed {
            self.syntax(CANONICAL_ZERO, "float_comparison_zero", subject)?;
        }
        Ok(())
    }

    /// py: line 316
    pub fn constant(&mut self, value: &Constant) -> Raises<()> {
        let ast = self.ast;
        let plain = std::mem::take(&mut self.plain);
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
                let open = match node {
                    ValueNode::SQLAnchor(anchor) => parameters::anchor_open(&anchor.physical_type),
                    _ => "CAST(",
                };
                self.syntax(open, "anchor_open", &reference)?;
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
                    let suffix = parameters::leaf_suffix(anchor, leaf)?;
                    let suffix = rows::uncollated(&suffix, plain);
                    self.syntax(suffix, "anchor_close", &reference)?;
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
        let plain = std::mem::take(&mut self.plain);
        let reference = Subject::from(value.original.r#ref());
        let opening = parameters::anchor_open(&value.physical_type);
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
        self.syntax(rows::uncollated(&suffix, plain), "anchor_close", &reference)?;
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
        if rows::null_cast(self.ast, self.family(), value, position) {
            let start = self.offset;
            let reference = Subject::from(value.original.original_ref());
            self.syntax("CAST(", "null_cast_open", &reference)?;
            self.scalar(operand, alias)?;
            let close = rows::null_cast_close(self.family(), &value.realization.tag);
            self.syntax(&close, "null_cast_close", &reference)?;
            self.enclose("null_cast", &reference, start);
            return Ok(());
        }
        if rows::read_as_float(self.ast, self.family(), value, operand) {
            return self.floated(value, operand, alias);
        }
        self.unfloated(value, position, alias)
    }

    /// The form of an operator or a call over a time or a `Duration`; false for any other.
    pub(super) fn duration(&mut self, value: &SQLOperation, alias: &str) -> Raises<bool> {
        let (ast, bound) = (self.ast, self.parameterized || self.slotted);
        let varies = |operand: &RowValue| {
            rows::holds_placeholder(operand) || bound && rows::reads_computed_column(ast, operand)
        };
        let family = self.family();
        let Some((asked, operands)) = durations::form(ast, family, value, &varies) else {
            return Ok(false);
        };
        let reference = Subject::from(value.original.original_ref());
        let [open, between, close] = match value.kind.as_str() {
            "arithmetic" => ["binary_open", "arithmetic_operator", "binary_close"],
            _ => [
                "scalar_call_open",
                "scalar_call_separator",
                "scalar_call_close",
            ],
        };
        // A second read of a conversion stands without its guards, but where it binds again.
        let placed = operands.iter().any(rows::holds_placeholder);
        let asked = match asked {
            TimeForm::Zoned(zoned) if self.unguarded && !placed => {
                TimeForm::Zoned(zoned.read_again())
            }
            asked => asked,
        };
        let (texts, end) = durations::texts(family, asked, self.bare);
        let further = (value.repeats.iter()).chain(operands.iter().filter(|_| !placed).cycle());
        let mut reads = operands.iter().chain(further);
        let outer = self.unguarded;
        for (index, text) in texts.iter().enumerate() {
            let operand = reads.next().ok_or_else(|| unrenderable("operand repeat"))?;
            self.unguarded = outer || index >= operands.len();
            // MySQL writes `local(i, "UTC")` as `i`.
            if !text.is_empty() {
                self.syntax(text, if index == 0 { open } else { between }, &reference)?;
            }
            let tag = &rows::realization_of(ast, operand, family).tag;
            // No operator knows the type of a bare NULL, and `instant` reads a text as a time.
            let cast = match operand {
                RowValue::SQLNull(_) => tag,
                _ if tag == "Text" => "Timestamp",
                _ => {
                    self.scalar(operand, alias)?;
                    continue;
                }
            };
            let start = self.offset;
            self.syntax("CAST(", "null_cast_open", &reference)?;
            self.scalar(operand, alias)?;
            let cast = rows::null_cast_close(family, cast);
            self.syntax(&cast, "null_cast_close", &reference)?;
            self.enclose("null_cast", &reference, start);
        }
        self.unguarded = outer;
        if !end.is_empty() {
            self.syntax(&end, close, &reference)?;
        }
        Ok(true)
    }

    /// An exact operand of `value` as `Float(operand)`.
    fn floated(&mut self, value: &SQLOperation, operand: &RowValue, alias: &str) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        self.syntax("CAST(", "cast_open", &reference)?;
        self.scalar(operand, alias)?;
        self.syntax(rows::float_cast(self.family()), "cast_close", &reference)?;
        self.enclose("cast", &reference, start);
        Ok(())
    }

    /// `operand` for one that no Float beside it converts.
    fn unfloated(&mut self, value: &SQLOperation, position: usize, alias: &str) -> Raises<()> {
        let operand = (value.operands.get(position)).ok_or_else(|| unrenderable("operand"))?;
        if rows::nested_decimal(self.ast, value, operand)
            && let RowValue::SQLOperation(nested) = operand
            && rows::decimal_computed(self.ast, self.family(), nested)
                .is_none_or(|computed| !computed.checked)
        {
            return self.operation(nested, alias, self.offset, ZeroTest::Plain);
        }
        let tested = rows::test_cast(self.ast, self.family(), value, position);
        if tested.is_none()
            && (position != 0 || !rows::int8_widened(self.ast, self.family(), value))
        {
            return self.column_apart(value, position, alias);
        }
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let (open, close, role, suffix) = if let Some(suffix) = tested {
            ("cast_open", "cast_close", "cast", suffix)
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
    /// equality of two columns (`pushed_equalities`) or a column of one value (`single_operands`), or
    /// where no index is to answer the comparison (`lookups`).
    fn column_apart(&mut self, value: &SQLOperation, position: usize, alias: &str) -> Raises<()> {
        let operand = (value.operands.get(position)).ok_or_else(|| unrenderable("operand"))?;
        let [open, close, role] = if self.pushed.get(value) == Some(&position) {
            [
                "equality_coalesce_open",
                "equality_coalesce_close",
                "equality_coalesce",
            ]
        } else if self.single.get(value) == Some(&position) {
            [
                "constant_coalesce_open",
                "constant_coalesce_close",
                "constant_coalesce",
            ]
        } else {
            self.plain = rows::plain_text(self.ast, self.family(), value, position);
            let hidden = self
                .hidden
                .tests
                .get(value)
                .is_some_and(|sides| sides.get(position) == Some(&true))
                && lookups::is_column(operand);
            let reference = Subject::from(value.original.original_ref());
            return self.lookup_key(hidden, &reference, |w| w.scalar(operand, alias));
        };
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        self.syntax("COALESCE(", open, &reference)?;
        self.scalar(operand, alias)?;
        self.syntax(")", close, &reference)?;
        self.enclose(role, &reference, start);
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

    /// Which operands of an operation take the binary COLLATE.
    pub(super) fn text_collates(&self, r#use: rows::TextUse, operands: &[RowValue]) -> Vec<bool> {
        rows::operand_collates(self.ast, self.family(), r#use, operands)
    }

    /// After a Text operand or key: the binary COLLATE, where it takes one.
    pub(super) fn collate(&mut self, takes: bool, subject: &Subject) -> Raises<()> {
        if takes {
            let text = rows::binary_collate(self.family());
            self.syntax(text, "collate_binary", subject)?;
        }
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
        if let RowValue::SQLOperation(op) = value
            && let Some((field, fault)) = self.guards.partitions.get(op).cloned()
        {
            let subject = Subject::from(op.original.original_ref());
            self.syntax("CASE WHEN ", "partition_guard_open", &subject)?;
            self.scalar(&field, alias)?;
            use crate::_project::project_sql_emission_first::PartitionFault;
            let then = match fault {
                PartitionFault::Divisor { offset } => {
                    if offset > 0 {
                        self.syntax(
                            &format!(" > {} OR ", i64::MAX - offset),
                            "partition_guard_high",
                            &subject,
                        )?;
                        self.scalar(&field, alias)?;
                    }
                    format!(" = {} THEN TRUE ELSE ", -offset)
                }
                PartitionFault::Product { low, high } => {
                    format!(" NOT BETWEEN {low} AND {high} THEN TRUE ELSE ")
                }
            };
            self.syntax(&then, "partition_guard_then", &subject)?;
            self.kept_value(value, alias, kept)?;
            self.syntax(" END", "partition_guard_close", &subject)?;
        } else {
            self.kept_value(value, alias, kept)?;
        }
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
        // What a guard tests again follows the conditions that a CASE in it would test.
        let read = value_id(value);
        let tests = self
            .guards
            .values
            .get(&read)
            .or_else(|| self.guards.columns.get(&read));
        let tests = tests.filter(|_| !self.testing).cloned();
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
                let char =
                    (captured.column.char_source()).filter(|_| !std::mem::take(&mut self.held));
                let tests = self.guards.checked.get(&(value_id(value), 0)).cloned();
                guarded(self, tests.as_ref(), alias, &reference, |w| {
                    w.char_open(char, &reference)?;
                    w.identifier(
                        &captured.scope.name,
                        "capture_scope",
                        &Subject::from(&captured.capture.r#ref()),
                    )?;
                    w.syntax(".", "capture_qualifier", &reference)?;
                    w.identifier(
                        &w.read_name(value, &captured.column),
                        "capture_column",
                        &Subject::from(&captured.column.terminal),
                    )?;
                    w.char_close(char, &reference)
                })?;
                self.enclose("capture", &reference, start);
                return Ok(());
            }
            RowValue::SQLStageReference(stage) => {
                let reference = Subject::from(stage.original.original_ref());
                return guarded(self, tests.as_ref(), alias, &reference, |w| {
                    w.stage_read(value, stage, alias)
                });
            }
            RowValue::SQLParameterRead(read) => return self.parameter_read(read),
            RowValue::SQLNull(null) => return self.constant(&Constant::SQLNull(null.clone())),
            RowValue::SQLAnchor(anchor) => {
                return self.constant(&Constant::SQLAnchor(anchor.clone()));
            }
            RowValue::SQLUnary(unary) => return self.constant(&Constant::SQLUnary(unary.clone())),
            RowValue::SQLOperation(operation) => operation,
        };
        let Some(tests) = tests else {
            return self.converted(value, kept, alias, start);
        };
        let reference = Subject::from(value.original.original_ref());
        guarded(self, Some(&tests), alias, &reference, |w| {
            let start = w.offset;
            w.converted(value, kept, alias, start)
        })
    }

    /// One column of a stage.
    fn stage_read(
        &mut self,
        value: &RowValue,
        stage: &rows::SQLStageReference,
        alias: &str,
    ) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(stage.original.original_ref());
        if let Some(averaged) = rows::averaged_values(value) {
            let recipe = rows::averaged_recipe(self.family(), &averaged)
                .ok_or_else(|| unrenderable("carried average"))?;
            return self.decimal_recipe(&recipe, &[averaged], &reference, alias, start);
        }
        let scope = stage
            .scope
            .as_ref()
            .map_or(alias, |symbol| symbol.name.as_str());
        let char = (stage.column.char_source()).filter(|_| !std::mem::take(&mut self.held));
        let tests = self.guards.checked.get(&(value_id(value), 0)).cloned();
        guarded(self, tests.as_ref(), alias, &reference, |w| {
            w.char_open(char, &reference)?;
            w.identifier(scope, "value_scope", &Subject::from(&stage.port))?;
            w.syntax(".", "value_qualifier", &reference)?;
            w.identifier(
                &w.read_name(value, &stage.column),
                "value_column",
                &Subject::from(&stage.column.terminal),
            )?;
            w.char_close(char, &reference)
        })?;
        self.enclose("reference", &reference, start);
        Ok(())
    }

    /// The name of the column that `value` reads, of the `bare` one in a guard's second value.
    fn read_name(&self, value: &RowValue, read: &StageColumn) -> String {
        let bare = self.guards.bare_reads.get(&value_id(value));
        bare.filter(|_| self.bare).unwrap_or(&read.name).clone()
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
            Some(computed) if !self.untyped.contains(value) => {
                self.decimal(value, computed, alias, start)
            }
            _ => {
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

    /// The `zero_test` of an equality that compares Floats, `Plain` for anything else.
    fn operation_zeros(&mut self, value: &SQLOperation, kept: Kept) -> ZeroTest {
        if let Some(test) = text_test(self.ast, &self.listed, value, kept) {
            return test;
        }
        let test = rows::time_test(self.ast, value, kept);
        // A column that no index is to answer stands in a COALESCE.
        let apart = self.pushed.contains_key(value)
            || self.single.contains_key(value)
            || self.hidden.tests.contains_key(value);
        if test != ZeroTest::Plain && !(apart && test == ZeroTest::Twice) {
            return test;
        }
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
            ("between", _) if rows::split_range(self.ast, self.family(), value) => {
                return ZeroTest::Plain;
            }
            ("between", [tested, low, high]) => {
                let float = self.any_float(&value.operands);
                let [value, low, high] = [tested, low, high].map(|part| self.zero_operand(part));
                return self.ordered_test(float, range_test(kept, value, low, high));
            }
            _ => return ZeroTest::Plain,
        };
        let float = self.any_float(&value.operands);
        let operands = [self.zero_operand(left), self.zero_operand(right)];
        let casts = rows::equality_operands(self.ast, self.family(), value);
        if (operands.iter().zip(&casts))
            .any(|(side, cast)| *side == Operand::Field && cast.is_some())
        {
            return digits_test(operator, kept, operands[0], operands[1]);
        }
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
        if let Some((recipe, values)) = rows::decimal_recipe(ast, family, value) {
            // A guard's second value fails for no divisor.
            let recipe = if self.bare {
                rows::bare_recipe(values.len())
            } else {
                recipe
            };
            return self.decimal_recipe(&recipe, &values, &reference, alias, start);
        }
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
                let is_one_of = |tags: &[&str]| {
                    tags.contains(&&*rows::realization_of(ast, operand, family).tag)
                };
                let by_row = self.guards.nulls.contains(&value_id(operand))
                    || self.by_row.contains(&reference)
                        && is_one_of(&["Date", "Timestamp", "Instant"]);
                // A column of a view can join two collations. MySQL refuses such a text beside NULL.
                let length = by_row && is_one_of(&["Text", "Enum"]);
                let [open, test, close] = match (by_row, value.original.negated(ast)) {
                    (true, true) if length => ["(NOT (LENGTH(", ") <=> NULL", "))"],
                    (true, false) if length => ["(LENGTH(", ") <=> NULL", ")"],
                    (true, true) => ["(NOT (", " <=> NULL", "))"],
                    (true, false) => ["(", " <=> NULL", ")"],
                    (false, true) => ["(", " IS NOT NULL", ")"],
                    (false, false) => ["(", " IS NULL", ")"],
                };
                self.syntax(open, "is_null_open", &reference)?;
                self.held = rows::whole_time(ast, value, 0, false);
                self.scalar(operand, alias)?;
                self.held = false;
                self.syntax(test, "is_null_test", &reference)?;
                self.syntax(close, "is_null_close", &reference)?;
                self.enclose("is_null", &reference, start);
                return Ok(());
            }
            ("between", [middle, _, _])
                if self.guards.ranges.contains(value)
                    && (rows::paired_middle(middle) || rows::split_range(ast, family, value)) =>
            {
                // MySQL skips the right operand of <= for a NULL left operand.
                // In particular the first comparison must start with the lower.
                let split = rows::split_range(ast, family, value);
                let zeroed = self.zeroed_range(value);
                let casts = rows::equality_operands(ast, family, value);
                let collates = self.text_collates(rows::TextUse::Order, operands);
                self.syntax("((", "between_open", &reference)?;
                for (i, bound, role, end) in [
                    (1, 1, "between_operator", " <= "),
                    (0, 1, "between_separator", ") AND ("),
                    (0, 2, "between_operator", " <= "),
                    (2, 2, "between_close", "))"),
                ] {
                    if split {
                        if i == 0
                            && rows::realization_of(ast, &operands[bound], family).tag == "Float"
                        {
                            self.floated(value, middle, alias)?;
                        } else {
                            self.unfloated(value, i, alias)?;
                        }
                    } else {
                        self.equality_side(casts[i], &reference, |w| {
                            w.compared(value, i, alias, true, collates[i])
                        })?;
                        self.canonical_zero(zeroed, &reference)?;
                        self.canonical_zero(i == 2 && test == ZeroTest::Zeros, &reference)?;
                    }
                    self.syntax(end, role, &reference)?;
                }
                self.enclose("between", &reference, start);
                return Ok(());
            }
            ("between", [tested, low, high]) if rows::split_range(ast, family, value) => {
                self.syntax("(", "between_open", &reference)?;
                for (at, bound, operator) in [(1, low, " >= "), (2, high, " <= ")] {
                    if at == 2 {
                        self.syntax(" AND ", "float_comparison_bound", &reference)?;
                    }
                    if rows::realization_of(ast, bound, family).tag == "Float" {
                        self.floated(value, tested, alias)?;
                    } else {
                        self.unfloated(value, 0, alias)?;
                    }
                    self.syntax(operator, "between_operator", &reference)?;
                    self.unfloated(value, at, alias)?;
                }
                self.syntax(")", "between_close", &reference)?;
                self.enclose("between", &reference, start);
                return Ok(());
            }
            ("between", [_, low, _]) => {
                // PostgreSQL takes a COLLATE in the lower bound only inside parentheses.
                let collates = self.text_collates(rows::TextUse::Order, operands);
                let plain = rows::plain_text(ast, family, value, 1);
                let collated = match low {
                    RowValue::SQLAnchor(anchor) => !plain && anchor.physical_type == "pg_text",
                    RowValue::SQLParameterRead(read) => !plain && read.physical_type == "pg_text",
                    _ => collates[1] && family == "postgres",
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
                    self.time_operand(value, 0, alias, true)?;
                    self.syntax(" >= ", "between_operator", &reference)?;
                    self.time_operand(value, 1, alias, true)?;
                    self.syntax(" AND ", "float_comparison_bound", &reference)?;
                    self.time_operand(value, 0, alias, true)?;
                    self.syntax(" <= ", "between_operator", &reference)?;
                    self.time_operand(value, 2, alias, true)?;
                    self.syntax(")", "between_close", &reference)?;
                    self.enclose("between", &reference, start);
                    return Ok(());
                }
                self.equality_side(casts[0], &reference, |w| {
                    w.compared(value, 0, alias, true, collates[0])
                })?;
                self.canonical_zero(zeroed, &reference)?;
                self.syntax(open, "between_operator", &reference)?;
                self.equality_side(casts[1], &reference, |w| {
                    w.compared(value, 1, alias, true, collates[1])
                })?;
                self.canonical_zero(zeroed, &reference)?;
                self.syntax(close, "between_separator", &reference)?;
                self.equality_side(casts[2], &reference, |w| {
                    w.compared(value, 2, alias, true, collates[2])
                })?;
                self.canonical_zero(zeroed, &reference)?;
                self.canonical_zero(test == ZeroTest::Zeros, &reference)?;
                self.syntax(")", "between_close", &reference)?;
                self.enclose("between", &reference, start);
                return Ok(());
            }
            ("scalar_call", _) => return self.scalar_call(value, alias, start, test),
            ("conditional", [yes, test, no]) => {
                let collates = self.text_collates(rows::TextUse::Mix, &[yes.clone(), no.clone()]);
                self.syntax("(CASE WHEN ", "conditional_open", &reference)?;
                self.scalar(test, alias)?;
                self.syntax(" THEN ", "conditional_then", &reference)?;
                self.scalar(yes, alias)?;
                self.collate(collates[0] || self.given_alone(value, 0), &reference)?;
                self.syntax(" ELSE ", "conditional_else", &reference)?;
                self.scalar(no, alias)?;
                self.collate(collates[1] || self.given_alone(value, 2), &reference)?;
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
                        w.time_operand(value, side, alias, true)
                    })?;
                    self.syntax(")", "membership_close", &reference)?;
                } else if self.looked.test(value) == Form::Twice && !self.zeroed(value) {
                    let roles = ["membership_open", "membership_operator", "membership_close"];
                    let equal = if negated { " <> " } else { " = " };
                    self.equality_twice(value, roles, equal, alias)?;
                } else {
                    let collates = self.text_collates(rows::TextUse::Equal, operands);
                    let zeroed = self.zeroed(value);
                    let casts = rows::equality_operands(ast, family, value);
                    if zeroed || casts.iter().any(Option::is_some) || collates.contains(&true) {
                        self.pushed.remove(value);
                    }
                    let turned = self.looked.test(value) == Form::Turned;
                    let of = |position: usize| if turned { 1 - position } else { position };
                    let first = of(0);
                    self.syntax("(", "membership_open", &reference)?;
                    self.equality_side(casts[first], &reference, |w| {
                        w.time_operand(value, first, alias, false)
                    })?;
                    self.collate(collates[first], &reference)?;
                    self.canonical_zero(zeroed, &reference)?;
                    let operator = if negated { " NOT IN (" } else { " IN (" };
                    self.syntax(operator, "membership_operator", &reference)?;
                    for position in 1..casts.len() {
                        if position > 1 {
                            self.syntax(", ", "membership_separator", &reference)?;
                        }
                        let position = of(position);
                        self.held = rows::whole_time(ast, value, position, false);
                        self.equality_side(casts[position], &reference, |w| {
                            w.column_apart(value, position, alias)
                        })?;
                        self.held = false;
                        self.collate(collates[position], &reference)?;
                        self.canonical_zero(zeroed, &reference)?;
                    }
                    self.syntax("))", "membership_close", &reference)?;
                }
                self.enclose("membership", &reference, start);
                return Ok(());
            }
            // Its conversion, where it needs one, is around it (`decimal_conversion`).
            ("cast", [operand]) if tag == "Decimal" => {
                self.scalar(operand, alias)?;
                self.enclose("cast", &reference, start);
                return Ok(());
            }
            ("cast", [operand]) => {
                let (open, close) = match (tag, family) {
                    ("Float", _) => ("CAST(", rows::float_cast(family)),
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
            let collates = self.text_collates(rows::TextUse::Order, operands);
            self.syntax("(", "comparison_open", &reference)?;
            self.scalar(left, alias)?;
            self.collate(collates[0], &reference)?;
            let token = operator_token(value, operator).ok_or_else(|| unrenderable("operator"))?;
            self.syntax(&token, "comparison_operator", &reference)?;
            self.scalar(right, alias)?;
            self.collate(collates[1], &reference)?;
            self.syntax(" ESCAPE '!'", "comparison_escape", &reference)?;
            self.syntax(")", "comparison_close", &reference)?;
            self.enclose("comparison", &reference, start);
            return Ok(());
        }
        if value.kind == "arithmetic" && self.duration(value, alias)? {
            self.enclose("binary", &reference, start);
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
        if rows::mysql_min_product(ast, family, value) {
            self.syntax("(CAST(", "int_product_open", &reference)?;
            self.operand(value, 0, alias)?;
            self.syntax(" AS DECIMAL(65, 0)) * ", "arithmetic_operator", &reference)?;
            self.operand(value, 1, alias)?;
            self.syntax(" DIV 1)", "int_product_close", &reference)?;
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
        let collates = match (value.kind.as_str(), operator) {
            ("comparison", "==" | "!=") => self.text_collates(rows::TextUse::Equal, operands),
            ("comparison", _) => self.text_collates(rows::TextUse::Order, operands),
            _ => vec![false; 2],
        };
        let zeroed = matches!(operator, "==" | "!=") && self.zeroed(value);
        let casts = rows::equality_operands(ast, family, value);
        // A CAST, a COLLATE or the sum with zero leaves MySQL no equality of two columns.
        let written = collates.contains(&true) || casts.iter().any(Option::is_some);
        if zeroed || test != ZeroTest::Plain || written {
            self.pushed.remove(value);
        } else if self.looked.test(value) == Form::Twice {
            let equal = operator_token(value, operator).ok_or_else(|| unrenderable("operator"))?;
            self.equality_twice(value, [roles[0], roles[1], roles[2]], &equal, alias)?;
            self.enclose(roles[3], &reference, start);
            return Ok(());
        }
        self.syntax("(", roles[0], &reference)?;
        if test != ZeroTest::Plain {
            if test == ZeroTest::Twice {
                let places =
                    rows::operand_places(operands).ok_or_else(|| unrenderable("two times"))?;
                self.twice(places, roles[1], &reference, |w, side| {
                    w.operand(value, side, alias)
                })?;
            } else {
                self.float_equality(test, operator, [0, 1], roles[1], &reference, |w, side| {
                    w.time_operand(value, side, alias, true)
                })?;
            }
            self.syntax(")", roles[2], &reference)?;
            self.enclose(roles[3], &reference, start);
            return Ok(());
        }
        let ordered = value.kind == "comparison" && matches!(operator, "<" | "<=" | ">" | ">=");
        let first = usize::from(self.looked.test(value) == Form::Turned);
        let second = 1 - first;
        self.equality_side(casts[first], &reference, |w| {
            w.compared(value, first, alias, ordered, collates[first])
        })?;
        self.canonical_zero(zeroed, &reference)?;
        let written = if value.kind == "comparison" {
            rows::written_operator(ast, self.alone, value, operator)
        } else {
            operator
        };
        let token = operator_token(value, written).ok_or_else(|| unrenderable("operator"))?;
        self.syntax(&token, roles[1], &reference)?;
        self.equality_side(casts[second], &reference, |w| {
            w.compared(value, second, alias, ordered, collates[second])
        })?;
        self.canonical_zero(zeroed, &reference)?;
        self.syntax(")", roles[2], &reference)?;
        self.enclose(roles[3], &reference, start);
        Ok(())
    }

    /// An equality of two columns as `Form::Twice`.
    fn equality_twice(
        &mut self,
        value: &SQLOperation,
        [open, operator, close]: [&str; 3],
        equal: &str,
        alias: &str,
    ) -> Raises<()> {
        let reference = Subject::from(value.original.original_ref());
        self.syntax("(", open, &reference)?;
        for coalesced in 0..2 {
            if coalesced == 1 {
                let joined = if equal == " = " { " AND " } else { " OR " };
                self.syntax(joined, "float_comparison_bound", &reference)?;
            }
            if let Some(position) = self.pushed.get_mut(value) {
                *position = coalesced;
            }
            self.held = rows::whole_time(self.ast, value, 0, false);
            self.column_apart(value, 0, alias)?;
            self.held = false;
            self.syntax(equal, operator, &reference)?;
            self.held = rows::whole_time(self.ast, value, 1, false);
            self.column_apart(value, 1, alias)?;
            self.held = false;
        }
        self.syntax(")", close, &reference)
    }

    /// The SQL of one exact Decimal rounding (rows::decimal_recipe), with its values at their
    /// marks.
    fn decimal_recipe(
        &mut self,
        recipe: &str,
        values: &[RowValue],
        reference: &Subject,
        alias: &str,
        start: i64,
    ) -> Raises<()> {
        for (text, value) in rows::recipe_parts(recipe) {
            if !text.is_empty() {
                self.syntax(text, "decimal_recipe_text", reference)?;
            }
            if let Some(value) = value {
                let value = values
                    .get(value)
                    .ok_or_else(|| unrenderable("recipe value"))?;
                self.scalar(value, alias)?;
            }
        }
        self.enclose("decimal_recipe", reference, start);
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
