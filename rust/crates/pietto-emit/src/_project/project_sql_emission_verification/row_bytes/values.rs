//! Re-read of VALUES and table functions.

use super::*;

impl RowBytes<'_> {
    fn function_select(&mut self, unit: &ValuesBody) -> Check<()> {
        let reference = sub(&unit.body.r#ref());
        let [column] = unit.columns.as_slice() else {
            return Err("ValueError: not enough values to unpack");
        };
        let subject = sub(&column.source.r#ref());
        let binding = unit.scope.name.as_str();
        self.syn("select", &reference, "SELECT ")?;
        self.ident("function_scope", &subject, binding)?;
        self.syn("function_qualifier", &subject, ".")?;
        self.ident("function_column", &subject, binding)?;
        self.syn("from", &reference, " FROM ")?;
        self.syn("function", &reference, "pg_catalog.generate_series")?;
        self.syn("function_open", &reference, "(")?;
        if unit.arguments.len() != 3 {
            return Err("ValueError: table function arity");
        }
        for (position, value) in unit.arguments.iter().enumerate() {
            if position > 0 {
                self.syn("separator", &reference, ", ")?;
            }
            self.syn("anchor_open", &reference, "CAST(")?;
            let token = value.to_string();
            self.t
                .take("literal", "Int", &reference, Some(&token), false)?;
            self.syn("anchor_close", &reference, " AS pg_catalog.int8)")?;
        }
        self.syn("function_close", &reference, ") AS ")?;
        self.ident("function_alias", &reference, binding)?;
        self.syn("function_columns_open", &reference, "(")?;
        self.ident("function_column_alias", &subject, binding)?;
        self.syn("function_columns_close", &reference, ")")
    }

    pub(super) fn values_select(&mut self, unit: &ValuesBody) -> Check<()> {
        let reference = sub(&unit.body.r#ref());
        if unit.function.is_some() {
            return self.function_select(unit);
        }
        if unit.rows.is_empty() || unit.r#final {
            self.syn("select", &reference, "SELECT ")?;
            for (position, column) in unit.columns.iter().enumerate() {
                let subject = sub(&column.source.r#ref());
                if position > 0 {
                    self.syn("separator", &subject, ", ")?;
                }
                if unit.rows.is_empty() {
                    self.syn("anchor_open", &subject, "CAST(")?;
                    let tag = column.realization.tag.as_str();
                    self.t.take("literal", tag, &subject, Some("NULL"), false)?;
                    let digits = rows::_decimal_parameters(self.family, &column.realization);
                    let suffix = parameters::anchor_suffix(&column.physical, digits)
                        .map_err(|_| "ValueError")?;
                    self.syn("anchor_close", &subject, &suffix)?;
                } else {
                    self.ident("values_scope", &subject, &unit.scope.name)?;
                    self.syn("values_qualifier", &subject, ".")?;
                    self.ident("values_column", &subject, &format!("c{position}"))?;
                }
                self.syn("alias", &subject, " AS ")?;
                self.ident("label", &sub(&column.export.r#ref()), &column.label)?;
            }
            if unit.rows.is_empty() {
                return self.syn("values_empty", &reference, " WHERE FALSE");
            }
            self.syn("values_open", &reference, " FROM (")?;
        }
        self.syn("values", &reference, "VALUES ")?;
        for (index, row) in unit.rows.iter().enumerate() {
            if index > 0 {
                self.syn("values_row_separator", &reference, ", ")?;
            }
            let open = if self.pg() { "(" } else { "ROW(" };
            self.syn("values_row_open", &reference, open)?;
            if row.len() != unit.columns.len() {
                return Err("ValueError: values row width");
            }
            for (position, (column, value)) in unit.columns.iter().zip(row).enumerate() {
                let subject = sub(&column.source.r#ref());
                let tag = column.realization.tag.as_str();
                if position > 0 {
                    self.syn("separator", &subject, ", ")?;
                }
                self.syn("anchor_open", &subject, "CAST(")?;
                let token = valuing::cell_token(tag, &valuing::literal(value), self.family);
                self.t.take("literal", tag, &subject, Some(&token), false)?;
                let digits = rows::_decimal_parameters(self.family, &column.realization);
                let suffix = parameters::anchor_suffix(&column.physical, digits)
                    .map_err(|_| "ValueError")?;
                self.syn("anchor_close", &subject, &suffix)?;
            }
            self.syn("values_row_close", &reference, ")")?;
        }
        if unit.r#final {
            self.syn("values_close", &reference, ") AS ")?;
            self.ident("values_alias", &reference, &unit.scope.name)?;
            self.syn("values_columns_open", &reference, " (")?;
            for (position, column) in unit.columns.iter().enumerate() {
                let subject = sub(&column.source.r#ref());
                if position > 0 {
                    self.syn("separator", &subject, ", ")?;
                }
                self.ident("values_column_alias", &subject, &format!("c{position}"))?;
            }
            self.syn("values_columns_close", &reference, ")")?;
        }
        Ok(())
    }
}
