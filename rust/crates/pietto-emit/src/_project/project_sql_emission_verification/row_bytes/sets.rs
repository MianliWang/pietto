//! Re-read of set operations.

use super::super::sets::{is_none, set_operand_digits};
use super::*;

/// The number of a row among those equal to it, the last and unnamed column of a set operand.
const NUMBERED: &str = ", ROW_NUMBER() OVER (PARTITION BY ";

/// Whether every operand gives this column of a set without NULL.
fn proven_non_null(unit: &SetBody, position: usize) -> bool {
    unit.operands.iter().all(|o| {
        (o.columns.get(position))
            .and_then(|c| c.realization.as_ref())
            .is_some_and(|r| r.nullable == BoolOrStr::Bool(false))
    })
}

/// Whether the rows of this column can hold `-0.0`, equal to `0.0` and another MySQL key.
fn holds_zeros(unit: &SetBody, position: usize) -> bool {
    (unit.columns.get(position)).is_some_and(|column| column.realization.tag == "Float")
}

/// Whether MySQL reads the set as groups of the rows of all its operands: it compares the two
/// zeros of a Float by their bits in the table of a set operation.
pub(super) fn in_groups(unit: &SetBody) -> bool {
    let keeps_all =
        unit.kind == SetOperationKind::Union && unit.quantifier == SetOperationQuantifier::All;
    !keeps_all && (0..unit.columns.len()).any(|position| holds_zeros(unit, position))
}

impl RowBytes<'_> {
    /// A walk with a limit runs from 0 to the limit of the query. For another one the number of the
    /// vertices that the same seeds and edges reach bounds the steps, as a shortest walk visits no
    /// vertex twice. A count of anything else could end it too early.
    fn distance_inputs(
        ast: &Ast,
        seed: &SetOperandBody,
        edge: &SetOperandBody,
        distance: &SetColumn,
    ) -> Check<()> {
        use pietto_plan::_project::project_sql_emission_parameters::SQLAnchor;
        use pietto_plan::py::SQLLiteralOrSQLParameter::SQLLiteral;
        let start = seed.columns.last().ok_or("recursive seed")?;
        let limit = edge.columns.last().ok_or("recursive bound")?;
        let required_int = |r: &Realization| r.tag == "Int" && r.nullable == BoolOrStr::Bool(false);
        // A slot would let a later binding change the traversal.
        let written = |anchor: &SQLAnchor| match &anchor.operand {
            SQLLiteral(leaf) => match &leaf.value {
                PyValue::Int(number) => Some(number.clone()),
                _ => None,
            },
            _ => None,
        };
        let literal = |column: &StageColumn| match &column.literal.as_ref()?.value {
            Chain::SQLAnchor(anchor) => written(anchor),
            _ => None,
        };
        let zero = PyInt::from(0);
        if !required_int(&distance.realization)
            || !start.realization.as_deref().is_some_and(required_int)
            || !limit.realization.as_deref().is_some_and(required_int)
        {
            return Err("recursive distance");
        }
        match (literal(start), literal(limit)) {
            (Some(first), Some(last)) if first == zero && last >= zero => return Ok(()),
            (None, Some(last)) if last == zero => {}
            _ => return Err("recursive distance"),
        }
        // The seeds start at 1 less the number of rows of the walk without distances.
        let (seeds, _) = (Self::whole_rows(seed)?, Self::whole_rows(edge)?);
        let Scan::Join(beside) = &seeds.scan else {
            return Err("recursive start");
        };
        let beside = &beside.body;
        let Producer::Unit(Unit::Row(total)) = &beside.inputs.1.producer else {
            return Err("recursive start");
        };
        let ([RowColumn::Value(first)], Scan::Stage(counted)) =
            (total.columns.as_slice(), &total.scan)
        else {
            return Err("recursive start");
        };
        let RowValue::SQLOperation(minus) = &first.value else {
            return Err("recursive start");
        };
        let [RowValue::SQLAnchor(one), RowValue::SQLStageReference(count)] =
            minus.operands.as_slice()
        else {
            return Err("recursive start");
        };
        let read = seeds.columns.last().and_then(RowColumn::copied);
        if !beside.equalities.is_empty()
            || beside.predicate.is_some()
            || beside.latest.is_some()
            || !read.is_some_and(|read| read.field.is_none())
            || minus.kind != "arithmetic"
            || minus.original.operator(ast) != Some("-")
            || written(one) != Some(PyInt::from(1))
            || total.predicate.is_some()
        {
            return Err("recursive start");
        }
        let counted = &counted.body;
        let groups = counted.aggregation.as_ref().ok_or("recursive count")?;
        let ([number], Scan::Named(reached)) = (groups.values.as_slice(), &counted.scan) else {
            return Err("recursive count");
        };
        let Unit::Set(reached) = &reached.body else {
            return Err("recursive count");
        };
        if number.function != "count"
            || number.argument.is_some()
            || !groups.keys.is_empty()
            || !groups.sets.is_empty()
            || counted.predicate.is_some()
            || number.column.terminal != count.column.terminal
            || reached.kind != SetOperationKind::RecursiveUnion
            || reached.columns.len() + 1 != seed.columns.len()
        {
            return Err("recursive count");
        }
        let [from, by] = reached.operands.as_slice() else {
            return Err("recursive count");
        };
        for (own, other) in [(seed, from), (edge, by)] {
            Self::whole_rows(other)?;
            let same = own.columns.iter().zip(&other.columns).all(|(own, other)| {
                match (&own.field, &other.field) {
                    (Some(own), Some(other)) => Arc::ptr_eq(own, other),
                    (None, None) => [own, other]
                        .iter()
                        .all(|column| column.realization.as_deref().is_some_and(is_none)),
                    _ => false,
                }
            });
            if !same {
                return Err("recursive count of another walk");
            }
        }
        Ok(())
    }

    /// The relation of an operand that gives every row of what it reads.
    fn whole_rows(operand: &SetOperandBody) -> Check<&RowBody> {
        match &operand.producer {
            Producer::Unit(Unit::Row(rows))
                if rows.predicate.is_none()
                    && rows.aggregation.is_none()
                    && rows.window.is_none()
                    && rows.laterals.is_empty() =>
            {
                Ok(rows)
            }
            _ => Err("recursive input"),
        }
    }

    fn walk_column(
        &mut self,
        unit: &SetBody,
        column: &SetColumn,
        reference: &RenderSubject,
        role: &str,
    ) -> Check<()> {
        let name = &unit.symbol.as_ref().ok_or("recursive name")?.name;
        self.ident("walk_scope", &sub(&unit.body.r#ref()), name)?;
        self.syn("qualifier", reference, ".")?;
        self.ident(role, &sub(&column.export.r#ref()), &column.label)
    }

    fn set_operand_select(
        &mut self,
        unit: &Arc<SetBody>,
        operand: &SetOperandBody,
        numbered: bool,
        tag: Option<usize>,
    ) -> Check<()> {
        let reference = sub(&operand.operand.r#ref());
        let alias = operand.symbol.name.as_str();
        let recursive = unit.kind == SetOperationKind::RecursiveUnion;
        let width = unit.columns.len() / 2;
        if !recursive {
            self.syn("set_operand_open", &reference, "(")?;
        }
        self.syn("select", &reference, "SELECT ")?;
        for (position, column) in operand.columns.iter().enumerate() {
            let subject = sub(&operand.inputs.get(position).ok_or("IndexError")?.r#ref());
            if position > 0 {
                self.syn("separator", &subject, ", ")?;
            }
            let output = unit.columns.get(position).ok_or("IndexError")?;
            if recursive && operand.position == 1 && position == 2 * width {
                self.walk_column(unit, output, &reference, "walk_distance")?;
                self.syn("walk_increment", &subject, " + 1")?;
            } else if column.realization.as_deref().is_some_and(is_none)
                || recursive && (width..2 * width).contains(&position)
            {
                let null = self.set_null(&output.realization, unit.r#final)?;
                self.syn("set_null", &subject, &null)?;
            } else {
                if recursive {
                    self.syn("set_cast_open", &subject, "CAST(")?;
                }
                self.set_value(unit, position, operand, (column, output), &subject)?;
                if recursive {
                    let text = output.realization.tag == "Text";
                    let close = if text && self.pg() {
                        " AS pg_catalog.text)".to_owned()
                    } else if text {
                        let bound = output
                            .realization
                            .domain
                            .get("max_characters")
                            .and_then(rows::int_wide)
                            .ok_or("recursive text bound")?;
                        if !(0..=rows::MYSQL_VARCHAR_CHARACTERS).contains(&bound) {
                            return Err("recursive text width");
                        }
                        format!(
                            " AS CHAR({}) CHARACTER SET utf8mb4)",
                            std::cmp::max(1, bound)
                        )
                    } else if self.pg() {
                        let carrier = output
                            .realization
                            .storage
                            .get("kind")
                            .ok_or("recursive type")?;
                        let name = ["int2", "int4", "int8"]
                            .into_iter()
                            .find(|tag| rows::str_is(carrier, &format!("pg_{tag}")))
                            .ok_or("recursive integer carrier")?;
                        format!(" AS pg_catalog.{name})")
                    } else {
                        " AS SIGNED)".to_owned()
                    };
                    self.syn("set_cast_close", &subject, &close)?;
                    if text && self.pg() {
                        self.syn("walk_collate", &subject, " COLLATE \"default\"")?;
                    } else {
                        self.collate(text, &subject)?;
                    }
                }
            }
            // MySQL's groups have the zero instead of its operands.
            let merged = self.pg() && in_groups(unit) && holds_zeros(unit, position);
            self.one_zero(merged, &subject)?;
            self.syn("alias", &subject, " AS ")?;
            // A final numbered or grouped set names its columns by position inside its
            // derived table.
            let label = if (self.numbered(unit) || self.grouped(unit)) && unit.r#final {
                format!("c{position}")
            } else {
                output.label.clone()
            };
            self.ident("label", &sub(&output.export.r#ref()), &label)?;
        }
        self.told_of_set(unit, alias, Some(operand), false)?;
        if numbered {
            self.syn("set_number_open", &reference, NUMBERED)?;
            for (position, column) in operand.columns.iter().enumerate() {
                let subject = sub(&operand.inputs.get(position).ok_or("IndexError")?.r#ref());
                if position > 0 {
                    self.syn("separator", &subject, ", ")?;
                }
                self.ident("set_number_scope", &subject, alias)?;
                self.syn("set_number_qualifier", &subject, ".")?;
                self.ident("set_number_column", &sub(&column.terminal), &column.name)?;
                self.collate(self.collated_key(column.realization.as_deref()), &subject)?;
                self.set_zero(unit, position, &subject)?;
            }
            self.set_number_close(unit, &reference)?;
        }
        self.set_tag(&reference, tag)?;
        self.syn("from", &reference, " FROM ")?;
        let mut copied = false;
        match &operand.producer {
            Producer::Source(bound) => {
                let source = operand.source.as_ref().ok_or("AttributeError: source")?;
                let relation = sub(&source.r#ref());
                self.ident("set_namespace", &relation, &bound.namespace)?;
                self.syn("set_qualifier", &relation, ".")?;
                self.ident("set_relation", &relation, &bound.name)?;
            }
            Producer::Unit(producer) => {
                let block = unit_subject(producer)?;
                copied = self.unit_read(producer, "set_reference", &block)?;
            }
            Producer::Unnest(_) => return Err("AttributeError: block"),
        }
        self.syn("set_alias", &reference, " AS ")?;
        self.ident("set_scope", &reference, alias)?;
        if let Producer::Unit(producer) = &operand.producer {
            self.copy_columns(producer, copied)?;
        }
        if !recursive {
            return self.syn("set_operand_close", &reference, ")");
        }
        if operand.position == 1 {
            let name = &unit.symbol.as_ref().ok_or("recursive name")?.name;
            let body = sub(&unit.body.r#ref());
            self.syn("walk_join", &reference, " INNER JOIN ")?;
            self.ident("walk_input", &body, name)?;
            self.syn("walk_on", &reference, " ON ")?;
            for (i, key) in operand.columns.iter().skip(width).enumerate() {
                if i != 0 {
                    self.syn("walk_and", &reference, " AND ")?;
                }
                if i == width {
                    // The final distance column alone has an end.
                    let distance = unit.columns.last().ok_or("recursive distance")?;
                    self.walk_column(unit, distance, &reference, "walk_distance")?;
                    self.syn("walk_bound", &reference, " < ")?;
                } else {
                    let vertex = unit.columns.get(i).ok_or("recursive vertex")?;
                    self.walk_column(unit, vertex, &reference, "walk_vertex")?;
                    self.collate(!self.pg() && vertex.realization.tag == "Text", &reference)?;
                    self.syn("walk_equal", &reference, " = ")?;
                }
                self.ident("set_input_scope", &reference, alias)?;
                self.syn("set_input_qualifier", &reference, ".")?;
                self.ident("set_input_column", &sub(&key.terminal), &key.name)?;
            }
        }
        Ok(())
    }

    /// One read of an operand, in the type of its column.
    fn set_value(
        &mut self,
        unit: &SetBody,
        position: usize,
        operand: &SetOperandBody,
        (column, output): (&StageColumn, &SetColumn),
        subject: &RenderSubject,
    ) -> Check<()> {
        // A column that some operand may give as NULL is nullable in every operand.
        let nullable = self.keeps_removed_rows(unit) && !proven_non_null(unit, position);
        if nullable {
            self.syn("set_nullable_open", subject, "IF(TRUE, ")?;
        }
        let close = match self.set_cast(column, output) {
            Some((digits, passes)) => {
                let guarded = passes && !self.pg();
                let open = if guarded { "JSON_VALUE(CAST(" } else { "CAST(" };
                self.syn("set_cast_open", subject, open)?;
                let target = decimals::spelling(self.family, digits);
                Some(if guarded {
                    format!(" AS JSON), _utf8mb4'$' RETURNING {target} ERROR ON ERROR)")
                } else {
                    format!(" AS {target})")
                })
            }
            None => None,
        };
        // The column of PostgreSQL's INTERSECT and EXCEPT has the type of the first operand, and
        // that of a UNION the type of any one whose rows alone are left.
        let size = |item: &rows::Realization| rows::_decimal_parameters("postgres", item);
        let own = column.realization.as_deref().and_then(size);
        let site = (std::ptr::from_ref(operand) as usize, position);
        let tests = self.guards.checked.get(&site).cloned();
        let typed = size(&output.realization).filter(|size| {
            self.pg()
                && close.is_none()
                && (unit.kind == SetOperationKind::Union
                    || std::ptr::eq(operand, &*unit.operands[0]))
                && (own != Some(*size) || tests.is_some() && column.open_digits())
        });
        if typed.is_some() {
            self.syn("set_type_open", subject, "CAST(")?;
        }
        let shown = self.pg() && unit.r#final && enums::ordered(column);
        let char = if shown {
            Some(ReadCast::Label)
        } else {
            column.char_source()
        };
        self.kept_case(tests.as_ref(), "", subject, |r| {
            r.char_open(char, subject)?;
            r.ident("set_input_scope", subject, &operand.symbol.name)?;
            r.syn("set_input_qualifier", subject, ".")?;
            r.ident("set_input_column", &sub(&column.terminal), &column.name)?;
            r.char_close(char, subject)
        })?;
        if let Some(size) = typed {
            let target = decimals::spelling("postgres", size);
            self.syn("set_type_close", subject, &format!(" AS {target})"))?;
        }
        let name = Self::collation_of(column.realization.as_deref());
        let differs = (output.inputs.iter())
            .filter(|input| !input.realization.as_deref().is_some_and(is_none))
            .any(|input| Self::collation_of(input.realization.as_deref()) != name);
        let removes = unit.kind != SetOperationKind::Union
            || unit.quantifier == SetOperationQuantifier::Distinct;
        let target = if self.pg() { "C" } else { "utf8mb4_0900_bin" };
        let walk = self.pg() && unit.kind == SetOperationKind::RecursiveUnion;
        let takes = !walk
            && (removes && self.collated_key(column.realization.as_deref())
                || differs && name.is_some_and(|name| name != target));
        self.collate(takes, subject)?;
        if let Some(close) = close {
            self.syn("set_cast_close", subject, &close)?;
        }
        if nullable {
            self.syn("set_nullable_close", subject, ", NULL)")?;
        }
        Ok(())
    }

    /// The NULL of a column that an operand has only None in: PostgreSQL's names the type.
    fn set_null(&self, column: &Realization, shown: bool) -> Check<String> {
        if !self.pg() {
            return Ok("NULL".to_owned());
        }
        let name = |kind: &str| rows::str_is(&column.storage["kind"], kind);
        let target = match column.tag.as_str() {
            // A Duration is a count of microseconds.
            "Int" | "Duration" => (["int2", "int4", "int8"].into_iter())
                .find(|own| name(&format!("pg_{own}")))
                .ok_or("set null")?,
            "Bool" => "bool",
            "Float" => "float8",
            "Text" => "text",
            "Date" => "date",
            "Timestamp" => "timestamp",
            "Instant" => "timestamptz",
            "UUID" => "uuid",
            "Bytes" => "bytea",
            "Json" => (["json", "jsonb"].into_iter())
                .find(|own| name(&format!("pg_{own}")))
                .ok_or("set null")?,
            "Decimal" => {
                let digits = rows::_decimal_parameters(self.family, column).ok_or("set null")?;
                return Ok(format!(
                    "CAST(NULL AS {})",
                    decimals::spelling(self.family, digits)
                ));
            }
            enums::TAG if shown => "text",
            enums::TAG => {
                let named = parameters::enum_type(&column.storage).ok_or("set null")?;
                return Ok(format!("CAST(NULL AS {named})"));
            }
            _ => return Err("set null"),
        };
        let collate = if column.tag == "Text"
            && Self::collation_of(Some(column)).ok_or("set text collation")? == "C"
        {
            " COLLATE \"C\""
        } else {
            ""
        };
        Ok(format!("CAST(NULL AS pg_catalog.{target}){collate}"))
    }

    /// The type of a Decimal column for an operand whose values have other places, or are Ints,
    /// and whether one of them may have too many digits before the point.
    fn set_cast(&self, read: &StageColumn, output: &SetColumn) -> Option<(decimals::Digits, bool)> {
        let read = read.realization.as_deref()?;
        let (precision, scale) = rows::_decimal_parameters(self.family, &output.realization)?;
        let (own, places) = set_operand_digits(self.family, read)?;
        (read.tag == "Int" || places != scale)
            .then_some(((precision, scale), own - places > precision - scale))
    }

    /// Whether a conversion of an operand can fail: a server gets no condition of a reader to
    /// push there, where it could test it for a row that the operand removes.
    pub(super) fn conversion_fails(&self, unit: &SetBody) -> bool {
        unit.operands.iter().any(|operand| {
            (operand.columns.iter().zip(&unit.columns))
                .any(|(read, output)| matches!(self.set_cast(read, output), Some((_, true))))
        })
    }

    /// MySQL's table of an INTERSECT or EXCEPT, which keeps the rows that the set removes.
    pub(super) fn keeps_removed_rows(&self, unit: &SetBody) -> bool {
        use SetOperationKind::{Except, Intersect};
        self.family == "mysql" && matches!(unit.kind, Intersect | Except) && !self.grouped(unit)
    }

    /// Whether the copies of the set's rows are numbered.
    fn numbered(&self, unit: &SetBody) -> bool {
        use SetOperationKind::{Except, Intersect};
        self.family == "mysql"
            && matches!(unit.kind, Intersect | Except)
            && unit.quantifier == SetOperationQuantifier::All
    }

    fn grouped(&self, unit: &SetBody) -> bool {
        self.family == "mysql" && in_groups(unit)
    }

    /// The one key that both zeros have, after a Float column of a grouped set.
    fn set_zero(&mut self, unit: &SetBody, position: usize, subject: &RenderSubject) -> Check<()> {
        if self.grouped(unit) && holds_zeros(unit, position) {
            self.syn("set_zero", subject, " + 0e0")?;
        }
        Ok(())
    }

    fn set_number_close(&mut self, unit: &SetBody, reference: &RenderSubject) -> Check<()> {
        self.syn("set_number_close", reference, ")")?;
        if self.grouped(unit) {
            self.syn("alias", reference, " AS ")?;
            self.ident("set_number_label", reference, "n")?;
        }
        Ok(())
    }

    fn set_tag(&mut self, reference: &RenderSubject, tag: Option<usize>) -> Check<()> {
        if let Some(tag) = tag {
            self.syn("set_tag_open", reference, &format!(", {tag} AS "))?;
            self.ident("set_tag_label", reference, "s")?;
        }
        Ok(())
    }

    fn set_group_read(&mut self, alias: &str, subject: &RenderSubject, name: &str) -> Check<()> {
        self.ident("set_group_scope", subject, alias)?;
        self.syn("set_group_qualifier", subject, ".")?;
        self.ident("set_group_column", subject, name)
    }

    /// The groups of the operands' rows, equal in every column and, for ALL, in their number,
    /// and the tags that a group of the set has: one for each operand of an INTERSECT, and for
    /// an EXCEPT the first operand's alone.
    fn set_groups(&mut self, unit: &SetBody, alias: &str) -> Check<()> {
        let reference = sub(&unit.body.r#ref());
        self.syn("set_group_open", &reference, " GROUP BY ")?;
        for (position, column) in unit.columns.iter().enumerate() {
            let subject = sub(&column.source.r#ref());
            if position > 0 {
                self.syn("separator", &subject, ", ")?;
            }
            self.set_group_read(alias, &subject, &format!("c{position}"))?;
            self.set_zero(unit, position, &subject)?;
        }
        if self.numbered(unit) {
            self.syn("separator", &reference, ", ")?;
            self.set_group_read(alias, &reference, "n")?;
        }
        let count = unit.operands.len();
        let (first, last) = match unit.kind {
            SetOperationKind::Union | SetOperationKind::RecursiveUnion => return Ok(()),
            SetOperationKind::Except => (" HAVING MAX(", ") = 1".to_owned()),
            SetOperationKind::Intersect => (" HAVING MIN(", format!(") = {count}")),
        };
        self.syn("set_having_open", &reference, first)?;
        self.set_group_read(alias, &reference, "s")?;
        self.syn("set_having_close", &reference, ") = 1")?;
        if unit.kind == SetOperationKind::Intersect {
            for tag in 2..=count {
                self.syn("set_having_open", &reference, " AND MAX(")?;
                self.set_group_read(alias, &reference, "s")?;
                let between = format!(" = {tag}) = 1");
                let close = if tag < count { &between } else { &last };
                self.syn("set_having_close", &reference, close)?;
            }
        }
        Ok(())
    }

    /// The set's columns, read from its own derived table, with its labels (`outer`) or the
    /// names inside it, which are positions in a final set.
    fn set_derived_columns(
        &mut self,
        unit: &Arc<SetBody>,
        alias: &str,
        distinct: bool,
        outer: bool,
    ) -> Check<()> {
        self.syn("select", &sub(&unit.body.r#ref()), "SELECT ")?;
        if distinct {
            self.syn("distinct", &sub(&unit.body.r#ref()), "DISTINCT ")?;
        }
        for (position, column) in unit.columns.iter().enumerate() {
            let subject = sub(&column.source.r#ref());
            if position > 0 {
                self.syn("separator", &subject, ", ")?;
            }
            let inner = if unit.r#final {
                format!("c{position}")
            } else {
                column.label.clone()
            };
            let member = outer && self.grouped(unit) && holds_zeros(unit, position);
            if member {
                self.syn("set_member_open", &subject, "ANY_VALUE(")?;
            }
            // A column of nothing but NULLs is a binary text for MySQL once it is stored.
            let removed = unit.operands.get(1..).unwrap_or_default();
            let absent = !outer
                && removed.iter().all(|operand| {
                    let column = operand.columns.get(position);
                    column.is_some_and(|c| c.realization.as_deref().is_some_and(is_none))
                });
            if absent {
                self.syn("set_null", &subject, "NULL")?;
            } else {
                self.ident("set_derived_scope", &subject, alias)?;
                self.syn("set_derived_qualifier", &subject, ".")?;
                self.ident("set_derived_column", &subject, &inner)?;
            }
            if member {
                self.syn("set_member_close", &subject, ")")?;
            }
            self.one_zero(member, &subject)?;
            self.syn("alias", &subject, " AS ")?;
            let label = if outer { &column.label } else { &inner };
            self.ident("label", &sub(&column.export.r#ref()), label)?;
        }
        self.told_of_set(unit, alias, None, outer && self.grouped(unit))
    }

    pub(super) fn set_select(&mut self, unit: &Arc<SetBody>) -> Check<()> {
        if unit.kind == SetOperationKind::RecursiveUnion {
            let [seed, edge] = unit.operands.as_slice() else {
                return Err("recursive arity");
            };
            if unit.quantifier != SetOperationQuantifier::Distinct
                || unit.r#final
                || seed.position != 0
                || edge.position != 1
                || seed.columns.len() != unit.columns.len()
                || edge.columns.len() != unit.columns.len()
            {
                return Err("recursive shape");
            }
            let width = pietto_ast::syntax_admission::recursive_width(unit.columns.len())
                .ok_or("recursive width")?;
            if let Some(distance) = unit.columns.get(2 * width) {
                Self::distance_inputs(self.ast, seed, edge, distance)?;
            }
            for (i, (vertex, key)) in unit
                .columns
                .iter()
                .zip(unit.columns.iter().skip(width))
                .take(width)
                .enumerate()
            {
                let tag = &vertex.realization.tag;
                if !matches!(tag.as_str(), "Int" | "Text")
                    || key.realization.tag != *tag
                    || !seed.columns[i + width]
                        .realization
                        .as_deref()
                        .is_some_and(is_none)
                    || ![&seed.columns[i], &edge.columns[i], &edge.columns[i + width]]
                        .iter()
                        .all(|c| c.realization.as_deref().is_some_and(|r| r.tag == *tag))
                {
                    return Err("recursive field types");
                }
            }
        }
        let reference = sub(&unit.body.r#ref());
        let all = unit.quantifier == SetOperationQuantifier::All;
        // MySQL loses duplicates of an ALL that outgrows its buffer, but no numbered row.
        let numbered = self.numbered(unit);
        let grouped = self.grouped(unit);
        // The client scans the final body; any other reader needs a table without them, and
        // the numbers leave neither.
        let alias = format!("u{}", unit.index);
        // A key lookup in MySQL's table of a UNION DISTINCT finds no NULL and a semijoin takes
        // its rows for one: a CTE is a SELECT DISTINCT of a UNION ALL.
        let distinct = self.family == "mysql"
            && unit.kind == SetOperationKind::Union
            && !all
            && !grouped
            && !unit.r#final;
        let derived =
            numbered || grouped || self.keeps_removed_rows(unit) && !unit.r#final || distinct;
        if derived {
            self.set_derived_columns(unit, &alias, distinct, true)?;
            self.syn("set_derived_open", &reference, " FROM (")?;
        }
        let operator = if grouped {
            " UNION ALL ".to_owned()
        } else if numbered {
            match unit.kind {
                SetOperationKind::Intersect => " INTERSECT DISTINCT ".to_owned(),
                _ => " EXCEPT DISTINCT ".to_owned(),
            }
        } else if distinct {
            " UNION ALL ".to_owned()
        } else {
            let spelling = crate::_project::project_sql_emission_sets::operator_spelling;
            format!(" {} ", spelling(unit.kind, unit.quantifier))
        };
        self.needs.sets |=
            self.family == "mysql" && !matches!(&*operator, " UNION ALL " | " UNION DISTINCT ");
        let count = unit.operands.len();
        if count < 2 {
            return Err("ValueError: set arity");
        }
        // Which operand a row of a grouped set comes from, or that an EXCEPT takes it away.
        let tag = |position: usize| match unit.kind {
            SetOperationKind::Intersect if grouped => Some(position + 1),
            SetOperationKind::Except if grouped => Some(if position == 0 { 1 } else { 2 }),
            _ => None,
        };
        if numbered && unit.kind == SetOperationKind::Except && count > 2 {
            // EXCEPT ALL takes away as many copies as its other operands hold together, so
            // one number runs through all of them.
            self.set_operand_select(unit, &unit.operands[0], true, tag(0))?;
            self.syn("set_operator", &reference, &operator)?;
            self.syn("set_union_open", &reference, "(")?;
            self.set_derived_columns(unit, &alias, false, false)?;
            self.syn("set_number_open", &reference, NUMBERED)?;
            for (position, column) in unit.columns.iter().enumerate() {
                let subject = sub(&column.source.r#ref());
                if position > 0 {
                    self.syn("separator", &subject, ", ")?;
                }
                let name = if unit.r#final {
                    format!("c{position}")
                } else {
                    column.label.clone()
                };
                self.ident("set_number_scope", &subject, &alias)?;
                self.syn("set_number_qualifier", &subject, ".")?;
                self.ident("set_number_column", &subject, &name)?;
                self.set_zero(unit, position, &subject)?;
            }
            self.set_number_close(unit, &reference)?;
            self.set_tag(&reference, tag(1))?;
            self.syn("set_derived_open", &reference, " FROM (")?;
            for (position, operand) in unit.operands.iter().enumerate().skip(1) {
                if position > 1 {
                    self.syn("set_union_operator", &reference, " UNION ALL ")?;
                }
                self.set_operand_select(unit, operand, false, None)?;
            }
            self.syn("set_derived_close", &reference, ") AS ")?;
            self.ident("set_derived_alias", &reference, &alias)?;
            self.syn("set_union_close", &reference, ")")?;
        } else {
            for _ in 0..count - 2 {
                self.syn("set_fold_open", &reference, "(")?;
            }
            self.set_operand_select(unit, &unit.operands[0], numbered, tag(0))?;
            for (position, operand) in unit.operands.iter().enumerate().skip(1) {
                self.syn("set_operator", &reference, &operator)?;
                self.set_operand_select(unit, operand, numbered, tag(position))?;
                if position < count - 1 {
                    self.syn("set_fold_close", &reference, ")")?;
                }
            }
        }
        if derived {
            self.syn("set_derived_close", &reference, ") AS ")?;
            self.ident("set_derived_alias", &reference, &alias)?;
        }
        if grouped {
            self.set_groups(unit, &alias)?;
        }
        let fenced = !self.pg() && !unit.r#final && self.conversion_fails(unit);
        if derived && self.keeps_removed_rows(unit) || fenced {
            let every_row = " LIMIT 18446744073709551615";
            self.syn("set_derived_limit", &reference, every_row)?;
        }
        Ok(())
    }
}
