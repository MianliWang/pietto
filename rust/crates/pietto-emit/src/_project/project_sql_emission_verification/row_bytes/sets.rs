//! Re-read of set operations.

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

impl RowBytes<'_> {
    fn set_operand_select(
        &mut self,
        unit: &SetBody,
        operand: &SetOperandBody,
        numbered: bool,
    ) -> Check<()> {
        let reference = sub(&operand.operand.r#ref());
        let alias = operand.symbol.name.as_str();
        self.syn("set_operand_open", &reference, "(")?;
        self.syn("select", &reference, "SELECT ")?;
        for (position, column) in operand.columns.iter().enumerate() {
            let subject = sub(&operand.inputs.get(position).ok_or("IndexError")?.r#ref());
            if position > 0 {
                self.syn("separator", &subject, ", ")?;
            }
            // A column that some operand may give as NULL is nullable in every operand.
            let nullable = self.keeps_removed_rows(unit) && !proven_non_null(unit, position);
            if nullable {
                self.syn("set_nullable_open", &subject, "IF(TRUE, ")?;
            }
            self.ident("set_input_scope", &subject, alias)?;
            self.syn("set_input_qualifier", &subject, ".")?;
            self.ident("set_input_column", &sub(&column.terminal), &column.name)?;
            if nullable {
                self.syn("set_nullable_close", &subject, ", NULL)")?;
            }
            self.syn("alias", &subject, " AS ")?;
            let output = unit.columns.get(position).ok_or("IndexError")?;
            // A final numbered set names its columns by position inside its derived table.
            let label = if self.numbered(unit) && unit.r#final {
                format!("c{position}")
            } else {
                output.label.clone()
            };
            self.ident("label", &sub(&output.export.r#ref()), &label)?;
        }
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
            }
            self.syn("set_number_close", &reference, ")")?;
        }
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
        self.syn("set_operand_close", &reference, ")")
    }

    /// MySQL's table of an INTERSECT or EXCEPT, which keeps the rows that the set removes.
    fn keeps_removed_rows(&self, unit: &SetBody) -> bool {
        use SetOperationKind::{Except, Intersect};
        self.family == "mysql" && matches!(unit.kind, Intersect | Except)
    }

    /// Whether the copies of the set's rows are numbered.
    fn numbered(&self, unit: &SetBody) -> bool {
        self.keeps_removed_rows(unit) && unit.quantifier == SetOperationQuantifier::All
    }

    /// The set's columns, read from its own derived table, with its labels (`outer`) or the
    /// names inside it, which are positions in a final set.
    fn set_derived_columns(
        &mut self,
        unit: &SetBody,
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
            self.ident("set_derived_scope", &subject, alias)?;
            self.syn("set_derived_qualifier", &subject, ".")?;
            self.ident("set_derived_column", &subject, &inner)?;
            self.syn("alias", &subject, " AS ")?;
            let label = if outer { &column.label } else { &inner };
            self.ident("label", &sub(&column.export.r#ref()), label)?;
        }
        Ok(())
    }

    pub(super) fn set_select(&mut self, unit: &SetBody) -> Check<()> {
        let reference = sub(&unit.body.r#ref());
        let all = unit.quantifier == SetOperationQuantifier::All;
        // MySQL loses duplicates of an ALL that outgrows its buffer, but no numbered row.
        let numbered = self.numbered(unit);
        // The client scans the final body; any other reader needs a table without them, and
        // the numbers leave neither.
        let alias = format!("u{}", unit.index);
        // A key lookup in MySQL's table of a UNION DISTINCT finds no NULL: a CTE that may
        // hold one is a SELECT DISTINCT of a UNION ALL.
        let distinct = self.family == "mysql"
            && unit.kind == SetOperationKind::Union
            && !all
            && !unit.r#final
            && (0..unit.columns.len()).any(|position| !proven_non_null(unit, position));
        let derived = numbered || self.keeps_removed_rows(unit) && !unit.r#final || distinct;
        if derived {
            self.set_derived_columns(unit, &alias, distinct, true)?;
            self.syn("set_derived_open", &reference, " FROM (")?;
        }
        let operator = if numbered {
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
        let count = unit.operands.len();
        if count < 2 {
            return Err("ValueError: set arity");
        }
        if numbered && unit.kind == SetOperationKind::Except && count > 2 {
            // EXCEPT ALL takes away as many copies as its other operands hold together, so
            // one number runs through all of them.
            self.set_operand_select(unit, &unit.operands[0], true)?;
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
            }
            self.syn("set_number_close", &reference, ")")?;
            self.syn("set_derived_open", &reference, " FROM (")?;
            for (position, operand) in unit.operands.iter().enumerate().skip(1) {
                if position > 1 {
                    self.syn("set_union_operator", &reference, " UNION ALL ")?;
                }
                self.set_operand_select(unit, operand, false)?;
            }
            self.syn("set_derived_close", &reference, ") AS ")?;
            self.ident("set_derived_alias", &reference, &alias)?;
            self.syn("set_union_close", &reference, ")")?;
        } else {
            for _ in 0..count - 2 {
                self.syn("set_fold_open", &reference, "(")?;
            }
            self.set_operand_select(unit, &unit.operands[0], numbered)?;
            for (position, operand) in unit.operands.iter().enumerate().skip(1) {
                self.syn("set_operator", &reference, &operator)?;
                self.set_operand_select(unit, operand, numbered)?;
                if position < count - 1 {
                    self.syn("set_fold_close", &reference, ")")?;
                }
            }
        }
        if derived {
            self.syn("set_derived_close", &reference, ") AS ")?;
            self.ident("set_derived_alias", &reference, &alias)?;
        }
        if derived && self.keeps_removed_rows(unit) {
            let every_row = " LIMIT 18446744073709551615";
            self.syn("set_derived_limit", &reference, every_row)?;
        }
        Ok(())
    }
}
